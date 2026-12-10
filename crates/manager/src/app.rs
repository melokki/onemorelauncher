use crate::local_plugins::{self, Change, Preview};
use crate::marketplace::{self, Catalogue, Cancel};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use crate::preferences::{self, Edit};
use iced::futures::channel::{mpsc, oneshot};
use iced::{Size, Subscription, Task, window};
use oml_config::{Paths, Preferences};
use oml_design_system::LauncherTheme;
use oml_ipc::{Command, ipc::{self, Endpoint, Instance, Reply}};
use std::os::unix::net::UnixListener;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area { Preferences, Extensions, System }

impl Area {
    pub const ALL: [Self; 3] = [Self::Preferences, Self::Extensions, Self::System];
    pub fn label(self) -> &'static str {
        match self { Self::Preferences => "Preferences", Self::Extensions => "Extensions", Self::System => "System" }
    }
    pub fn pages(self) -> &'static [Page] {
        match self {
            Self::Preferences => &[Page::General, Page::Appearance, Page::Shortcuts, Page::Search],
            Self::Extensions => &[Page::Discover, Page::Installed, Page::ExtensionUpdates],
            Self::System => &[Page::Diagnostics, #[cfg(feature = "dev-tools")] Page::Developer, #[cfg(feature = "dev-tools")] Page::Gallery, Page::Storage, Page::Updates, Page::About],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page { General, Appearance, Shortcuts, Search, Discover, Installed, ExtensionUpdates, PluginDetail, Installation, Diagnostics, Storage, #[cfg(feature = "dev-tools")] Developer, #[cfg(feature = "dev-tools")] Gallery, Updates, About }

impl Page {
    pub fn area(self) -> Area {
        match self {
            Self::General | Self::Appearance | Self::Shortcuts | Self::Search => Area::Preferences,
            Self::Discover | Self::Installed | Self::ExtensionUpdates | Self::PluginDetail | Self::Installation => Area::Extensions,
            Self::Diagnostics | Self::Storage | Self::Updates | Self::About => Area::System,
            #[cfg(feature = "dev-tools")] Self::Developer | Self::Gallery => Area::System,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General", Self::Appearance => "Appearance", Self::Shortcuts => "Shortcuts", Self::Search => "Search",
            Self::Discover => "All", Self::Installed => "Installed", Self::ExtensionUpdates => "Updates", Self::PluginDetail => "Plugin details", Self::Installation => "Local package",
            Self::Diagnostics => "Diagnostics", Self::Storage => "Storage & caches", Self::Updates => "Updates", Self::About => "About",
            #[cfg(feature = "dev-tools")] Self::Developer => "Performance Lab",
            #[cfg(feature = "dev-tools")] Self::Gallery => "Components",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::General => "≡", Self::Appearance => "◐", Self::Shortcuts => "⌘", Self::Search => "⌕",
            Self::Discover => "◇", Self::Installed => "▤", Self::ExtensionUpdates => "↻", Self::PluginDetail => "▤", Self::Installation => "↓", Self::Diagnostics => "∿", Self::Storage => "▣", Self::Updates => "↻", Self::About => "ⓘ",
            #[cfg(feature = "dev-tools")] Self::Developer => "⌁",
            #[cfg(feature = "dev-tools")] Self::Gallery => "▤",
        }
    }
    pub fn heading(self) -> &'static str {
        match self {
            Self::General => "General", Self::Appearance => "Appearance", Self::Shortcuts => "Shortcuts", Self::Search => "Search",
            Self::Discover | Self::Installed | Self::ExtensionUpdates => "Extensions", Self::PluginDetail => "Extension settings", Self::Installation => "Install local package", Self::Diagnostics => "Diagnostics", Self::Storage => "Storage & caches", Self::Updates => "Updates", Self::About => "About",
            #[cfg(feature = "dev-tools")] Self::Developer => "Performance Lab",
            #[cfg(feature = "dev-tools")] Self::Gallery => "Component Gallery",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Connection { Checking, Connected, Offline, Unavailable(String) }
impl Connection {
    pub fn label(&self) -> &str {
        match self { Self::Checking => "Checking…", Self::Connected => "Launcher connected", Self::Offline => "Launcher not running", Self::Unavailable(_) => "Connection unavailable" }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    MarketplaceRefresh, MarketplaceLoaded(Result<Catalogue, String>),
    MarketplaceSelect(String), MarketplaceCancelReview, MarketplaceInstall(String, bool),
    MarketplaceUpdateAll, MarketplaceConfirmAll,
    ExtensionSearch(String), ToggleAdvanced, ToggleBuildLogs, DismissNotice(u64, String), DismissCurrentNotice, RequestPluginDefaults, CancelDialog, FocusNext(bool), Quit,
    BuildLogScrolled(f32), FollowBuildLog, CopyBuildLog(String), DismissBuildFailure,
    MarketplaceProgress(u64, String), MarketplaceFinished(Box<Snapshot>, Result<String, String>),
    MarketplaceCancel, MarketplaceClearCache, MarketplaceConfirmClearCache, MarketplaceCancelClearCache,
    PackagePath(String), InspectPackage, PackageInspected(Result<Box<Preview>, String>), InstallPackage, ReplaceLocalPackage,
    RequestPluginChange(String, Change), ConfirmPluginChange(String, Change),
    SelectPlugin(String), PluginSetting(String, String, String), PluginTextInput(String, String, String), PluginDefaults, SavePluginSettings, DiscardPluginDraft,
    QueryPluginInfo, PluginInfoLoaded(crate::plugin_settings::InfoResult),
    Navigate(Page), Activate(Page), Opened(window::Id), Closed(window::Id), Refresh, ReloadConfiguration,
    Refreshed(Box<Snapshot>), IpcFailed(String),
    Edit(Edit), ShortcutInput(String), ThemeInput(String), SaveShortcut, SaveTheme,
    RecordPluginShortcut(String, String), ClearPluginShortcut(String, String),
    RecordShortcut, RecordedKey(iced::keyboard::Key, iced::keyboard::Modifiers), CancelShortcutRecording, ResetShortcut,
    ConfirmReset, CancelReset, ResetHistory,
    StartLauncher, StartOnboarding, OnboardingNext, OnboardingBack, FinishOnboarding,
    Saved(Box<Snapshot>, Result<String, String>),
    #[cfg(feature = "dev-tools")] Gallery(crate::gallery::Interaction),
    #[cfg(feature = "dev-tools")] SampleResources,
    #[cfg(feature = "dev-tools")] RunBenchmark,
    #[cfg(feature = "dev-tools")] DeveloperCopy(bool),
    #[cfg(feature = "dev-tools")] DeveloperFinished(bool, Result<String, String>),
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub preferences: Option<Preferences>,
    pub theme: Option<LauncherTheme>,
    pub config_path: Option<String>,
    pub config_error: Option<String>,
    pub connection: Connection,
    pub login_entry: Result<bool, String>,
    pub installed: bool,
    pub plugins: Result<Vec<crate::plugin_settings::Entry>, String>,
}

pub struct App {
    pub page: Page,
    pub marketplace: Option<Catalogue>,
    pub marketplace_review: Option<String>,
    pub marketplace_review_all: bool,
    pub extension_search: String,
    pub marketplace_progress: String,
    pub marketplace_loading: bool,
    pub catalogue_error: Option<String>,
    pub building_plugin: Option<String>,
    pub build_logs_open: bool,
    pub build_log_follow: bool,
    pub build_failure: Option<(Option<String>, String)>,
    pub confirm_plugin_defaults: bool,
    pub advanced_open: bool,
    pub detail_origin: Page,
    pub artwork: crate::components::Artwork,
    notice_generation: u64,
    pub marketplace_cancel: Option<Cancel>,
    pub marketplace_clear_confirm: bool,
    marketplace_generation: u64,
    marketplace_auto_attempted: bool,
    catalogue_manual_refresh: bool,
    uninstalling_plugin: Option<String>,
    pub selected_plugin: Option<String>,
    pub plugin_draft: crate::plugin_settings::Draft,
    pub plugin_info: Option<crate::plugin_settings::InfoResult>,
    pub plugin_info_loading: bool,
    pub package_path: String,
    pub package_preview: Option<Box<Preview>>,
    pub pending_plugin_change: Option<(String, Change)>,
    #[cfg(feature = "dev-tools")] pub gallery: crate::gallery::State,
    #[cfg(feature = "dev-tools")] pub developer: crate::developer::State,
    pub theme: LauncherTheme,
    pub dark: LauncherTheme,
    pub light: LauncherTheme,
    pub snapshot: Snapshot,
    pub refreshing: bool,
    pub last_snapshot_at: Option<std::time::Instant>,
    pub saving: bool,
    pub shortcut_input: String,
    pub recording_shortcut: bool,
    pub recording_plugin: Option<(String, String)>,
    pub theme_input: String,
    pub confirm_reset: bool,
    pub notice: Option<Result<String, String>>,
    close_pending: bool,
    pub onboarding: Option<usize>,
    first_refresh: bool,
    start_launcher: bool,
    finishing_onboarding: bool,
    pub ipc_error: Option<String>,
    id: window::Id,
}

pub fn run(page: Page, listener: UnixListener, start_launcher: bool) -> iced::Result {
    iced::daemon(move || App::boot(page, &listener, start_launcher), App::update, crate::view::manager)
        .title(|_: &App, _: window::Id| String::from("One More Launcher Manager"))
        .theme(|app: &App, _: window::Id| app.theme.iced())
        .subscription(|app: &App| Subscription::batch([
            window::close_events().map(Message::Closed),
            window::close_requests().map(Message::Closed),
            if app.recording_shortcut {
                iced::event::listen_with(|event, _, _| match event {
                    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, repeat: false, .. }) => Some(Message::RecordedKey(key, modifiers)),
                    iced::Event::Window(window::Event::Unfocused) => Some(Message::CancelShortcutRecording),
                    _ => None,
                })
            } else { iced::event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape), repeat: false, .. }) => Some(Message::CancelDialog),
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab), modifiers, repeat: false, .. }) if status == iced::event::Status::Ignored => Some(Message::FocusNext(modifiers.shift())),
                _ => None,
            }) },
        ]))
        .run()
}

impl App {
    fn boot(page: Page, listener: &UnixListener, start_launcher: bool) -> (Self, Task<Message>) {
        let (mut sender, receiver) = mpsc::channel(16);
        let worker = listener.try_clone().and_then(|listener| std::thread::Builder::new().name("oml-manager-ipc".into()).spawn(move || {
            if let Err(error) = ipc::serve(listener, |command| {
                let page = match command {
                    Command::Quit => return Reply::from(sender.try_send(Message::Quit).is_ok()),
                    Command::ShowSettings => Page::General,
                    Command::ShowMarketplace => Page::Discover,
                    Command::ShowAbout => Page::About,
                    _ => return Reply::Rejected,
                };
                Reply::from(sender.try_send(Message::Activate(page)).is_ok())
            }) {
                let _ = sender.try_send(Message::IpcFailed(error.to_string()));
            }
        }));
        let (id, open) = window::open(window::Settings {
            size: Size::new(900.0, 660.0),
            min_size: Some(Size::new(720.0, 520.0)),
            position: window::Position::Centered,
            decorations: true,
            resizable: true,
            exit_on_close_request: false,
            ..window::Settings::default()
        });
        let dark = LauncherTheme::dark().expect("bundled theme tested");
        let light = LauncherTheme::light().expect("bundled theme tested");
        let mut app = Self {
            page, marketplace: marketplace::cached().ok(), marketplace_review: None, marketplace_review_all: false, extension_search: String::new(), marketplace_progress: String::new(),
            marketplace_loading: false, catalogue_error: None, building_plugin: None, build_logs_open: false, build_log_follow: true, build_failure: None, confirm_plugin_defaults: false, advanced_open: false, detail_origin: Page::Discover, artwork: Default::default(), notice_generation: 0,
            marketplace_cancel: None, marketplace_clear_confirm: false, marketplace_generation: 0, marketplace_auto_attempted: false, catalogue_manual_refresh: false, uninstalling_plugin: None, selected_plugin: None, plugin_draft: Default::default(), plugin_info: None, plugin_info_loading: false, package_path: String::new(), package_preview: None, pending_plugin_change: None, theme: dark.clone(), dark, light,
            #[cfg(feature = "dev-tools")] gallery: Default::default(),
            #[cfg(feature = "dev-tools")] developer: crate::developer::State::default(),
            snapshot: Snapshot { preferences: None, theme: None, config_path: None, config_error: None, connection: Connection::Checking, login_entry: Err("Checking…".into()), installed: false, plugins: Err("Not loaded".into()) },
            refreshing: true, last_snapshot_at: None, saving: false, shortcut_input: String::new(), recording_shortcut: false, recording_plugin: None, theme_input: String::new(),
            confirm_reset: false, notice: None, close_pending: false, onboarding: None, first_refresh: true, start_launcher, finishing_onboarding: false, ipc_error: None, id,
        };
        if let Err(error) = worker { app.ipc_error = Some(error.to_string()); }
        (app, Task::batch([Task::run(receiver, std::convert::identity), open.map(Message::Opened), refresh()]))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let previous = self.notice.clone();
        let completion = matches!(&message, Message::Saved(..) | Message::MarketplaceFinished(..));
        let task = self.reduce(message);
        if completion || previous != self.notice {
            self.notice_generation = self.notice_generation.wrapping_add(1);
            Task::batch([task, self.expire_success()])
        } else { task }
    }

    fn reduce(&mut self, message: Message) -> Task<Message> {
        if let Message::PluginInfoLoaded(info) = message {
            self.plugin_info_loading = false;
            self.saving = false;
            if self.close_pending { return iced::exit(); }
            if self.page == Page::PluginDetail
                && self.plugin_entry().is_some_and(|entry| entry.manifest.as_ref().ok() == Some(info.manifest.as_ref()) && matches!(entry.enabled, Ok(true))) {
                self.plugin_info = Some(info);
            }
            return Task::none();
        }
        // A quit requested during a save/build is terminal. Do not reopen
        // the Manager or start another operation while its worker unwinds.
        if self.close_pending && !matches!(&message, Message::Saved(..) | Message::Refreshed(..)
            | Message::MarketplaceLoaded(..) | Message::MarketplaceFinished(..) | Message::PackageInspected(..)) {
            return Task::none();
        }
        #[cfg(feature = "dev-tools")]
        if let Message::DeveloperFinished(benchmark,result) = &message {
            self.developer.finish(*benchmark,result.clone());
            return Task::none();
        }
        #[cfg(feature = "dev-tools")]
        if self.page == Page::Gallery && self.gallery.dialog && matches!(&message,
            Message::Navigate(_) | Message::Refresh | Message::FocusNext(_) | Message::CopyBuildLog(_) | Message::Gallery(_))
            && !matches!(&message, Message::Gallery(crate::gallery::Interaction::Confirm | crate::gallery::Interaction::Expired(_))) {
            return Task::none();
        }
        // A confirmation must not allow keyboard or pointer activation of underlying controls.
        if !self.close_pending && (self.pending_plugin_change.is_some() || self.confirm_plugin_defaults || self.marketplace_review.is_some() || self.marketplace_review_all || self.confirm_reset || self.marketplace_clear_confirm) && !matches!(&message,
            Message::ConfirmPluginChange(..) | Message::PluginDefaults | Message::CancelDialog |
            Message::MarketplaceInstall(..) | Message::MarketplaceConfirmAll | Message::MarketplaceCancelReview |
            Message::ResetHistory | Message::CancelReset | Message::MarketplaceConfirmClearCache | Message::MarketplaceCancelClearCache |
            Message::Quit | Message::Closed(_) | Message::Activate(_) | Message::Opened(_) | Message::DismissNotice(..) | Message::DismissCurrentNotice | Message::IpcFailed(_)) {
            return Task::none();
        }
        match message {
            #[cfg(feature = "dev-tools")]
            Message::Gallery(interaction) if self.page == Page::Gallery => {
                let follow = matches!(&interaction, crate::gallery::Interaction::Follow);
                if let Some(notice) = self.gallery.interact(interaction) {
                    let transient = notice.is_ok();
                    self.gallery.notice_generation = self.gallery.notice_generation.wrapping_add(1);
                    self.gallery.notice = Some(notice);
                    if transient { return notice_timer(Message::Gallery(crate::gallery::Interaction::Expired(self.gallery.notice_generation))); }
                }
                if follow { return iced::widget::operation::snap_to(iced::widget::Id::new(crate::gallery::LOG_ID), iced::widget::scrollable::RelativeOffset::START); }
            }
            #[cfg(feature = "dev-tools")]
            Message::SampleResources if !self.developer.busy => return self.developer.run(false),
            #[cfg(feature = "dev-tools")]
            Message::RunBenchmark if !self.developer.busy => return self.developer.run(true),
            #[cfg(feature = "dev-tools")]
            Message::DeveloperCopy(benchmark) => return iced::clipboard::write(if benchmark { self.developer.benchmark.clone() } else { self.developer.resources.clone() }),
            Message::RequestPluginDefaults if !self.saving && !self.refreshing && self.page == Page::PluginDetail && !self.plugin_dirty() => self.confirm_plugin_defaults = true,
            Message::CancelDialog => { #[cfg(feature = "dev-tools")] { self.gallery.dialog = false; } self.confirm_reset = false; self.marketplace_clear_confirm = false; self.pending_plugin_change = None; self.confirm_plugin_defaults = false; self.marketplace_review = None; self.marketplace_review_all = false; }
            Message::FocusNext(reverse) => return if reverse { iced::widget::operation::focus_previous() } else { iced::widget::operation::focus_next() },
            Message::DismissCurrentNotice => self.notice = None,
            Message::ToggleAdvanced => self.advanced_open = !self.advanced_open,
            Message::ToggleBuildLogs => {
                self.build_logs_open = !self.build_logs_open;
                if self.build_logs_open { self.build_log_follow = true; return follow_build_log(); }
            }
            Message::BuildLogScrolled(distance_from_end) => self.build_log_follow = distance_from_end <= 2.0,
            Message::FollowBuildLog => { self.build_log_follow = true; return follow_build_log(); }
            Message::CopyBuildLog(output) => return iced::clipboard::write(output),
            Message::DismissBuildFailure => self.build_failure = None,
            Message::DismissNotice(generation, expected) => {
                if generation == self.notice_generation && matches!(&self.notice, Some(Ok(message)) if message == &expected) { self.notice = None; }
            }
            Message::MarketplaceRefresh if !self.saving && !self.refreshing && self.page.area() == Area::Extensions => {
                return self.refresh_catalogue(true);
            }
            Message::MarketplaceLoaded(result) => {
                self.saving = false;
                self.marketplace_cancel = None;
                self.marketplace_progress.clear();
                let was_loading = self.marketplace_loading;
                let manual_refresh = std::mem::take(&mut self.catalogue_manual_refresh);
                self.marketplace_loading = false;
                let plugin = self.building_plugin.take();
                match result {
                    Ok(catalogue) => {
                        self.artwork.clear_icons(); self.marketplace = Some(catalogue); self.catalogue_error = None;
                        if manual_refresh { self.notice = Some(Ok("Extension catalogue refreshed.".into())); }
                    }
                    Err(error) if was_loading => { self.catalogue_error = Some(error); self.build_logs_open = true; },
                    Err(error) => { self.build_failure = Some((plugin, error)); self.build_logs_open = true; self.refreshing = true; if self.close_pending { return iced::exit(); } return refresh(); },
                }
                if self.close_pending { return iced::exit(); }
                if self.catalogue_error.is_some() { return follow_build_log(); }
            }
            Message::ExtensionSearch(query) => self.extension_search = query,
            Message::MarketplaceSelect(id) if !self.saving && !self.refreshing && self.marketplace_target(&id) => {
                if self.marketplace.as_ref().is_some_and(|c| c.offers.iter().any(|o| o.manifest.id == id)) {
                    self.marketplace_review_all = false;
                    self.marketplace_review = Some(id);
                    self.marketplace_clear_confirm = false;
                    self.notice = None;
                }
            }
            Message::MarketplaceCancelReview => { self.marketplace_review = None; self.marketplace_review_all = false; }
            Message::MarketplaceInstall(id, enable) if !self.saving && !self.refreshing && self.marketplace_target(&id) && self.marketplace_review.as_ref() == Some(&id) => {
                let Some(catalogue) = self.marketplace.clone() else { return Task::none(); };
                let Some(offer) = catalogue.offers.iter().find(|offer| offer.manifest.id == id) else { return Task::none(); };
                let Ok(entries) = &self.snapshot.plugins else { return Task::none(); };
                let expected = match entries.iter().find(|entry| entry.id == id) {
                    Some(entry) => match &entry.manifest {
                        Ok(old) if marketplace::newer(&old.version, &offer.manifest.version) => Some(old.clone()),
                        _ => return Task::none(),
                    },
                    None => None,
                };
                self.marketplace_review = None;
                self.notice = None;
                self.marketplace_progress = "Preparing source build…".into();
                self.building_plugin = Some(id.clone());
                self.build_logs_open = false;
                let (cancel, generation) = self.start_marketplace();
                return marketplace_task(cancel, generation, move |cancel, progress| {
                    let result = marketplace::build_install(&catalogue, &id, expected.as_ref(), enable, &cancel, progress).map_err(|error| error.to_string());
                    Message::MarketplaceFinished(Box::new(read_snapshot()), result)
                });
            }
            Message::MarketplaceUpdateAll if !self.saving && !self.refreshing && self.page == Page::ExtensionUpdates && self.update_count() > 1 => {
                self.marketplace_review = None;
                self.marketplace_review_all = true;
            }
            Message::MarketplaceConfirmAll if !self.saving && !self.refreshing && self.marketplace_review_all => {
                let Some(catalogue) = self.marketplace.clone() else { return Task::none(); };
                let updates: Vec<_> = self.updates().into_iter().cloned().collect();
                self.marketplace_review_all = false;
                self.marketplace_review = None;
                self.building_plugin = None;
                self.build_logs_open = false;
                self.marketplace_progress = "Preparing updates…".into();
                self.notice = None;
                let (cancel, generation) = self.start_marketplace();
                return marketplace_task(cancel, generation, move |cancel, mut progress| {
                    let mut notices = Vec::new();
                    let mut failed = false;
                    for old in updates {
                        if cancel.load(Ordering::Acquire) { notices.push("Remaining updates cancelled.".into()); failed = true; break; }
                        match marketplace::build_install(&catalogue, &old.id, Some(&old), false, &cancel, &mut progress) {
                            Ok(notice) => notices.push(notice),
                            Err(error) => { notices.push(format!("{}: {error}", old.name)); failed = true; break; }
                        }
                    }
                    let result = if failed { Err(notices.join("\n")) } else { Ok(notices.join("\n")) };
                    Message::MarketplaceFinished(Box::new(read_snapshot()), result)
                });
            }
            Message::MarketplaceProgress(generation, progress) if self.marketplace_cancel.is_some() && self.marketplace_generation == generation => {
                if self.marketplace_progress != progress {
                    self.marketplace_progress = progress;
                    if self.build_logs_open && self.build_log_follow { return follow_build_log(); }
                }
            }
            Message::MarketplaceFinished(snapshot, result) => {
                self.saving = false;
                self.marketplace_cancel = None;
                self.marketplace_progress.clear();
                self.marketplace_loading = false;
                let plugin = self.building_plugin.take();
                self.build_logs_open = result.is_err();
                self.build_log_follow = true;
                match result {
                    Ok(notice) => self.notice = Some(Ok(compact_build_notice(&notice))),
                    Err(error) => self.build_failure = Some((plugin, error)),
                }
                self.install_snapshot(*snapshot);
                if self.close_pending { return iced::exit(); }
                if self.build_failure.is_some() { return follow_build_log(); }
                return Task::none();
            }
            Message::MarketplaceCancel => {
                if let Some(cancel) = &self.marketplace_cancel { cancel.store(true, Ordering::Release); }
            }
            Message::MarketplaceClearCache if !self.saving && !self.refreshing && self.page == Page::Storage => {
                self.marketplace_clear_confirm = true;
                self.marketplace_review = None;
            }
            Message::MarketplaceCancelClearCache => self.marketplace_clear_confirm = false,
            Message::MarketplaceConfirmClearCache if !self.saving && !self.refreshing && self.marketplace_clear_confirm && self.page == Page::Storage => {
                self.marketplace_clear_confirm = false;
                self.saving = true;
                self.notice = None;
                return operation(marketplace::clear_build_cache);
            }
            Message::PackagePath(path) if !self.saving && !self.refreshing && self.page == Page::Installation => {
                self.package_path = path;
                self.package_preview = None;
                self.notice = None;
            }
            Message::InspectPackage if !self.saving && !self.refreshing && self.page == Page::Installation => {
                self.saving = true;
                self.package_preview = None;
                self.notice = None;
                return inspect_package(self.package_path.clone());
            }
            Message::PackageInspected(result) => {
                self.saving = false;
                match result {
                    Ok(preview) => self.package_preview = Some(preview),
                    Err(error) => self.notice = Some(Err(error)),
                }
                if self.close_pending { return iced::exit(); }
            }
            message @ (Message::InstallPackage | Message::ReplaceLocalPackage) if !self.saving && !self.refreshing && self.page == Page::Installation => {
                let Some(preview) = self.package_preview.take() else { return Task::none(); };
                let replacement = if matches!(message, Message::ReplaceLocalPackage) {
                    let Some(expected) = self.snapshot.plugins.as_ref().ok().and_then(|entries| entries.iter()
                        .find(|entry| entry.id == preview.manifest.id)).and_then(|entry| entry.manifest.as_ref().ok())
                        .filter(|manifest| manifest.version == preview.manifest.version).cloned() else {
                        self.notice = Some(Err("Installed package changed; refresh and inspect again".into()));
                        return Task::none();
                    };
                    Some(expected)
                } else { None };
                self.selected_plugin = Some(preview.manifest.id.clone());
                self.detail_origin = Page::Installed;
                self.advanced_open = false;
                self.page = Page::PluginDetail;
                self.saving = true;
                self.notice = None;
                return operation(move || match replacement {
                    Some(expected) => local_plugins::replace_local_for_user(&expected, &preview),
                    None => local_plugins::install_for_user(&preview),
                });
            }
            Message::RequestPluginChange(id, change) if !self.saving && !self.refreshing && self.page == Page::PluginDetail && self.selected_plugin.as_ref() == Some(&id) => {
                self.pending_plugin_change = Some((id, change));
                self.confirm_plugin_defaults = false;
            }
            Message::ConfirmPluginChange(id, change) if !self.saving && !self.refreshing && self.page == Page::PluginDetail && self.selected_plugin.as_ref() == Some(&id) && self.pending_plugin_change.as_ref() == Some(&(id.clone(), change)) => {
                let Some(manifest) = self.plugin_entry().and_then(|entry| entry.manifest.as_ref().ok()).cloned() else { return Task::none(); };
                self.pending_plugin_change = None;
                if change == Change::Uninstall { self.uninstalling_plugin = Some(id); }
                self.saving = true;
                self.notice = None;
                return operation(move || local_plugins::change_for_user(&manifest, change));
            }
            Message::QueryPluginInfo if !self.saving && !self.refreshing && !self.marketplace_loading && !self.plugin_dirty() && !self.plugin_info_loading && self.page == Page::PluginDetail => {
                let Some(manifest) = self.plugin_entry().filter(|entry| matches!(entry.enabled, Ok(true)))
                    .and_then(|entry| entry.manifest.as_ref().ok()).filter(|manifest| manifest.settings_mode.is_some()).cloned() else { return Task::none(); };
                self.plugin_info_loading = true;
                self.saving = true;
                self.plugin_info = None;
                return query_plugin_info(manifest);
            }
            Message::SelectPlugin(id) if !self.saving && !self.refreshing => {
                self.plugin_info = None;
                self.pending_plugin_change = None;
                if matches!(self.page, Page::Discover | Page::Installed | Page::ExtensionUpdates) { self.detail_origin = self.page; }
                self.advanced_open = false;
                self.selected_plugin = Some(id);
                self.page = Page::PluginDetail;
                self.reset_plugin_draft();
                return reset_scroll();
            }
            Message::PluginSetting(plugin, id, value) if !self.saving && !self.refreshing && self.page == Page::PluginDetail && self.selected_plugin.as_ref() == Some(&plugin) => {
                if self.plugin_dirty() { return Task::none(); }
                if let Some(current) = self.plugin_draft.get_mut(&id) { *current = value; }
                return self.save_plugin_settings();
            }
            Message::PluginTextInput(plugin, id, value) if !self.saving && !self.refreshing && self.page == Page::PluginDetail && self.selected_plugin.as_ref() == Some(&plugin) => {
                if let Some(current) = self.plugin_draft.get_mut(&id) { *current = value; }
            }
            Message::DiscardPluginDraft if !self.saving && !self.refreshing => { self.reset_plugin_draft(); self.notice = None; }
            Message::PluginDefaults if !self.saving && !self.refreshing && self.page == Page::PluginDetail && self.confirm_plugin_defaults => {
                self.confirm_plugin_defaults = false;
                if let Some(entry) = self.plugin_entry() && let Ok(manifest) = &entry.manifest {
                    let defaults = manifest.settings.iter().map(|field| (field.id.clone(), field.default.clone())).collect();
                    self.plugin_draft = crate::plugin_settings::draft(&defaults);
                    return self.save_plugin_settings();
                }
            }
            Message::SavePluginSettings if !self.saving && !self.refreshing && self.page == Page::PluginDetail => {
                return self.save_plugin_settings();
            }
            Message::Navigate(page) => {
                if page != Page::PluginDetail { self.plugin_info = None; }
                self.recording_shortcut = false;
                self.recording_plugin = None;
                #[cfg(feature = "dev-tools")] { self.gallery.leave(); }
                if self.page.area() != Area::Extensions && page.area() == Area::Extensions { self.marketplace_auto_attempted = false; }
                if self.page == Page::PluginDetail && page != Page::PluginDetail { self.reset_plugin_draft(); }
                self.marketplace_review = None; self.marketplace_review_all = false; self.marketplace_clear_confirm = false; self.confirm_plugin_defaults = false; self.page = page; self.confirm_reset = false; self.pending_plugin_change = None;
                return Task::batch([reset_scroll(), self.maybe_refresh_catalogue()]);
            }
            Message::Activate(page) => {
                if page != Page::PluginDetail { self.plugin_info = None; }
                self.recording_shortcut = false;
                self.recording_plugin = None;
                #[cfg(feature = "dev-tools")] { self.gallery.leave(); }
                self.confirm_plugin_defaults = false;
                if self.page.area() != Area::Extensions && page.area() == Area::Extensions { self.marketplace_auto_attempted = false; }
                if self.page == Page::PluginDetail && page != Page::PluginDetail { self.reset_plugin_draft(); }
                self.marketplace_review_all = false;
                if page == Page::Discover && !self.saving { self.onboarding = None; }
                self.marketplace_review = None;
                self.marketplace_clear_confirm = false;
                self.page = page;
                self.confirm_reset = false;
                self.pending_plugin_change = None;
                return Task::batch([window::minimize(self.id, false), window::gain_focus(self.id), reset_scroll(), self.maybe_refresh_catalogue()]);
            }
            Message::Opened(id) if id == self.id => return window::gain_focus(id),
            Message::Quit => return self.reduce(Message::Closed(self.id)),
            Message::Closed(id) if id == self.id => {
                if self.saving {
                    self.close_pending = true;
                    if let Some(cancel) = &self.marketplace_cancel { cancel.store(true, Ordering::Release); }
                }
                else { return iced::exit(); }
            }
            Message::ReloadConfiguration if !self.refreshing && !self.saving && matches!(&self.snapshot.connection, Connection::Connected) => {
                self.saving = true;
                self.notice = None;
                return operation(|| {
                    Endpoint::for_user().and_then(|endpoint| endpoint.send(Command::ReloadConfig)).map_err(|error| error.to_string())?;
                    Ok("Configuration reloaded.".into())
                });
            }
            Message::Refresh if !self.refreshing && !self.saving => {
                self.refreshing = true;
                self.snapshot.connection = Connection::Checking;
                return refresh();
            }
            Message::Refreshed(snapshot) => {
                self.refreshing = false;
                self.install_snapshot(*snapshot);
                if self.close_pending { return iced::exit(); }
                if self.first_refresh {
                    self.first_refresh = false;
                    if self.page == Page::General && self.snapshot.preferences.as_ref().is_some_and(|p| !p.general.onboarding_completed) && self.snapshot.config_error.is_none() {
                        self.onboarding = Some(0);
                    }
                    if self.start_launcher && self.snapshot.config_error.is_none()
                        && matches!(&self.snapshot.connection, Connection::Offline)
                    {
                        self.saving = true;
                        return operation(crate::startup::start_now);
                    }
                }
                return self.maybe_refresh_catalogue();
            }
            Message::IpcFailed(error) => self.ipc_error = Some(error),
            Message::StartLauncher if !self.refreshing && !self.saving && matches!(&self.snapshot.connection, Connection::Offline) => {
                self.saving = true;
                self.notice = None;
                return operation(crate::startup::start_now);
            }
            Message::StartOnboarding if self.editable() => { self.onboarding = Some(0); self.notice = None; }
            Message::OnboardingNext if !self.saving && !self.refreshing => {
                self.onboarding = self.onboarding.map(|n| (n + 1).min(3));
                self.notice = None;
            }
            Message::OnboardingBack if !self.saving && !self.refreshing => {
                self.onboarding = self.onboarding.map(|n| n.saturating_sub(1));
                self.notice = None;
            }
            Message::FinishOnboarding if self.editable() && self.onboarding.is_some() => {
                self.finishing_onboarding = true;
                return self.edit(Edit::CompleteOnboarding);
            }
            Message::Edit(edit) => return self.edit(edit),
            Message::RecordShortcut if self.shortcut_editable() && self.page == Page::Shortcuts && self.onboarding.is_none() => {
                self.recording_plugin = None;
                self.recording_shortcut = true;
                self.notice = None;
            }
            Message::RecordPluginShortcut(plugin, command) if self.shortcut_editable() && self.onboarding.is_none()
                && matches!(self.page, Page::Shortcuts | Page::PluginDetail) => {
                if self.snapshot.plugins.as_ref().is_ok_and(|entries| entries.iter().any(|entry| entry.id == plugin
                    && entry.enabled == Ok(true) && entry.manifest.as_ref().is_ok_and(|manifest| manifest.command(&command).is_some_and(|c| c.global_shortcut)))) {
                    self.recording_plugin = Some((plugin, command));
                    self.recording_shortcut = true;
                    self.notice = None;
                }
            }
            Message::ClearPluginShortcut(plugin, command) if self.shortcut_editable() && !self.recording_shortcut
                && matches!(self.page, Page::Shortcuts | Page::PluginDetail) => {
                return self.edit(Edit::PluginShortcut(plugin, command, None));
            }
            Message::CancelShortcutRecording => { self.recording_shortcut = false; self.recording_plugin = None; },
            Message::RecordedKey(key, modifiers) if self.recording_shortcut => {
                use iced::keyboard::{Key, key::Named};
                if key == Key::Named(Named::Escape) && modifiers.is_empty() {
                    self.recording_shortcut = false;
                    self.recording_plugin = None;
                } else if let Some(value) = recorded_shortcut(&key, modifiers) {
                    self.recording_shortcut = false;
                    let target = self.recording_plugin.take();
                    if self.shortcut_editable() {
                        if let Some((plugin, command)) = target { return self.edit(Edit::PluginShortcut(plugin, command, Some(value))); }
                        self.shortcut_input = value;
                    }
                }
            }
            Message::ResetShortcut if self.shortcut_editable() && self.page == Page::Shortcuts => {
                self.recording_shortcut = false;
                self.shortcut_input = Preferences::default().shortcuts.toggle_launcher;
            }
            Message::ShortcutInput(value) if self.editable() => self.shortcut_input = value,
            Message::ThemeInput(value) if self.editable() => self.theme_input = value,
            Message::SaveShortcut if !self.recording_shortcut && self.shortcut_editable() => return self.edit(Edit::Shortcut(self.shortcut_input.clone())),
            Message::SaveTheme if self.custom_theme_can_apply() => return self.edit(Edit::Theme(self.theme_input.clone())),
            Message::ConfirmReset if self.editable() && self.page == Page::Search && matches!(&self.snapshot.connection, Connection::Connected) => self.confirm_reset = true,
            Message::CancelReset => self.confirm_reset = false,
            Message::ResetHistory if self.editable() && self.confirm_reset && self.page == Page::Search && matches!(&self.snapshot.connection, Connection::Connected) => {
                self.confirm_reset = false;
                self.saving = true;
                self.notice = None;
                return operation(preferences::reset_history);
            }
            Message::Saved(snapshot, result) => {
                self.saving = false;
                // Keep retryable input only when the persisted baseline is unchanged.
                // A concurrent edit must be reviewed rather than overwritten on retry.
                let retry_preferences = result.is_err() && self.snapshot.preferences.is_some()
                    && self.snapshot.preferences == snapshot.preferences;
                let preference_drafts = retry_preferences.then(|| (self.theme_input.clone(), self.shortcut_input.clone()));
                let plugin_retry = if result.is_err() && self.page == Page::PluginDetail && self.plugin_dirty() {
                    self.plugin_entry().cloned().map(|entry| (entry, self.plugin_draft.clone()))
                } else { None };
                let uninstall = self.uninstalling_plugin.take();
                let leave_detail = result.is_ok() && self.page == Page::PluginDetail
                    && uninstall.as_ref().is_some_and(|id| self.selected_plugin.as_ref() == Some(id));
                if leave_detail { self.page = Page::Installed; self.selected_plugin = None; }

                if self.finishing_onboarding {
                    self.finishing_onboarding = false;
                    if result.is_ok() { self.onboarding = None; self.page = Page::General; }
                }
                // Settings already have a stable inline saved indicator. Avoid a new
                // toast/timer for each click of a numeric stepper.
                self.notice = match result {
                    Ok(message) if message == "Plugin settings saved. Applied on its next query." || message == "Launcher is responding. Try your activation shortcut." => None,
                    other => Some(other),
                };
                self.install_snapshot(*snapshot);
                if let Some((theme, shortcut)) = preference_drafts {
                    self.theme_input = theme;
                    self.shortcut_input = shortcut;
                }
                if let Some((old, draft)) = plugin_retry
                    && self.plugin_entry().is_some_and(|new| crate::plugin_settings::same_baseline(&old, new)) {
                    self.plugin_draft = draft;
                }
                if self.close_pending { return iced::exit(); }
                if leave_detail { return Task::batch([reset_scroll(), self.maybe_refresh_catalogue()]); }
                return self.maybe_refresh_catalogue();
            }
            _ => {}
        }
        Task::none()
    }

    fn marketplace_target(&self, id: &str) -> bool {
        marketplace_target(self.page, self.selected_plugin.as_deref(), self.plugin_dirty(), id)
    }

    pub fn updates(&self) -> Vec<&oml_plugin_sdk::manifest::Manifest> {
        let (Some(catalogue), Ok(entries)) = (&self.marketplace, &self.snapshot.plugins) else { return Vec::new(); };
        entries.iter().filter_map(|entry| entry.manifest.as_ref().ok()).filter(|old| {
            catalogue.offers.iter().any(|offer| offer.manifest.id == old.id && marketplace::newer(&old.version, &offer.manifest.version))
        }).collect()
    }

    pub fn update_count(&self) -> usize { self.updates().len() }

    fn maybe_refresh_catalogue(&mut self) -> Task<Message> {
        if self.page.area() == Area::Extensions && !self.saving && !self.refreshing && !self.marketplace_auto_attempted
            && !self.marketplace.as_ref().is_some_and(Catalogue::fresh)
            && !matches!(&self.notice, Some(Err(_))) && self.build_failure.is_none() && !self.plugin_dirty() {
            return self.refresh_catalogue(false);
        }
        Task::none()
    }

    fn refresh_catalogue(&mut self, manual: bool) -> Task<Message> {
        self.marketplace_auto_attempted = true;
        self.marketplace_review_all = false;
        self.marketplace_review = None;
        self.marketplace_clear_confirm = false;
        if manual { self.notice = None; }
        self.catalogue_manual_refresh = manual;
        self.marketplace_progress = "Fetching official source catalogue…".into();
        self.marketplace_loading = true;
        self.catalogue_error = None;
        self.build_logs_open = false;
        self.building_plugin = None;
        let (cancel, generation) = self.start_marketplace();
        marketplace_task(cancel, generation, |cancel, progress| {
            Message::MarketplaceLoaded(marketplace::discover(&cancel, progress).map_err(|error| error.to_string()))
        })
    }

    fn start_marketplace(&mut self) -> (Cancel, u64) {
        self.saving = true;
        self.build_failure = None;
        self.build_log_follow = true;
        self.marketplace_generation = self.marketplace_generation.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.marketplace_cancel = Some(cancel.clone());
        (cancel, self.marketplace_generation)
    }

    pub fn shortcut_editable(&self) -> bool {
        cfg!(target_os = "macos") && self.editable() && matches!(&self.snapshot.connection, Connection::Connected)
    }

    pub fn editable(&self) -> bool {
        !self.refreshing && !self.saving && self.snapshot.preferences.is_some()
    }

    pub fn custom_theme_can_apply(&self) -> bool {
        self.editable() && preferences::custom_theme_valid(&self.theme_input)
            && self.snapshot.preferences.as_ref().is_some_and(|prefs| prefs.appearance.theme != self.theme_input.trim())
    }

    fn install_snapshot(&mut self, snapshot: Snapshot) {
        self.recording_shortcut = false;
        self.recording_plugin = None;
        if let Some(theme) = &snapshot.theme {
            // Custom theme files may change without changing their name.
            if palette_key(theme.palette) != palette_key(self.theme.palette) { self.artwork = Default::default(); }
            self.theme = theme.clone();
        }
        if let Some(prefs) = &snapshot.preferences {
            self.shortcut_input = prefs.shortcuts.toggle_launcher.clone();
            self.theme_input = preferences::custom_theme_input(&prefs.appearance.theme).to_owned();
        }
        self.artwork.clear_icons();
        self.snapshot = snapshot;
        if self.plugin_info.as_ref().is_some_and(|info| !self.plugin_entry().is_some_and(|entry|
            entry.manifest.as_ref().ok() == Some(info.manifest.as_ref()) && matches!(entry.enabled, Ok(true)))) {
            self.plugin_info = None;
        }
        self.last_snapshot_at = Some(std::time::Instant::now());
        self.pending_plugin_change = None;
        self.reset_plugin_draft();
    }

    pub fn plugin_entry(&self) -> Option<&crate::plugin_settings::Entry> {
        let id = self.selected_plugin.as_ref()?;
        self.snapshot.plugins.as_ref().ok()?.iter().find(|entry| &entry.id == id)
    }

    pub fn plugin_dirty(&self) -> bool {
        self.plugin_entry().and_then(|entry| entry.values.as_ref().ok())
            .is_some_and(|values| crate::plugin_settings::draft(values) != self.plugin_draft)
    }

    fn save_plugin_settings(&mut self) -> Task<Message> {
        let Some(entry) = self.plugin_entry() else { return Task::none(); };
        let (Ok(manifest), Ok(expected)) = (&entry.manifest, &entry.values) else { return Task::none(); };
        match crate::plugin_settings::parse(manifest, &self.plugin_draft) {
            Ok(values) if &values != expected => {
                let (manifest, expected) = (manifest.clone(), expected.clone());
                self.saving = true;
                self.notice = None;
                operation(move || crate::plugin_settings::save(&manifest, &expected, &values))
            }
            Ok(_) => { self.reset_plugin_draft(); self.notice = None; Task::none() },
            Err(error) => { self.notice = Some(Err(error)); Task::none() }
        }
    }

    fn expire_success(&mut self) -> Task<Message> {
        let Some(Ok(message)) = &self.notice else { return Task::none(); };
        if !transient_notice(message) { return Task::none(); }
        let generation = self.notice_generation;
        let expected = message.clone();
        notice_timer(Message::DismissNotice(generation, expected))
    }

    fn reset_plugin_draft(&mut self) {
        self.plugin_draft = self.plugin_entry().and_then(|entry| entry.values.as_ref().ok())
            .map(crate::plugin_settings::draft).unwrap_or_default();
    }

    fn edit(&mut self, edit: Edit) -> Task<Message> {
        if !self.editable() { return Task::none(); }
        let Some(expected) = self.snapshot.preferences.clone() else { return Task::none(); };
        self.saving = true;
        self.notice = None;
        operation(move || preferences::save(&expected, edit))
    }

}

/// One-shot expiry shared by real and development-only notifications.
fn notice_timer(message: Message) -> Task<Message> {
    let (send, receive) = oneshot::channel();
    if std::thread::Builder::new().name("oml-notice".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        let _ = send.send(());
    }).is_err() { return Task::none(); }
    Task::perform(async move { let _ = receive.await; }, move |()| message.clone())
}

fn marketplace_target(page: Page, selected: Option<&str>, dirty: bool, id: &str) -> bool {
    matches!(page, Page::Discover | Page::Installed | Page::ExtensionUpdates)
        || (page == Page::PluginDetail && selected == Some(id) && !dirty)
}

fn follow_build_log() -> Task<Message> {
    iced::widget::operation::snap_to(iced::widget::Id::new(crate::components::operation::LOG_SCROLL), iced::widget::scrollable::RelativeOffset::START)
}

pub const CONTENT_SCROLL: &str = "manager-content";
fn reset_scroll() -> Task<Message> {
    iced::widget::operation::snap_to(iced::widget::Id::new(CONTENT_SCROLL), iced::widget::scrollable::RelativeOffset::START)
}

fn palette_key(p: oml_design_system::Palette) -> [iced::Color; 8] {
    [p.background, p.surface, p.selection, p.border, p.accent_bright, p.muted, p.success, p.warning]
}

/// Keep partial-success and authorization warnings visible. Deliberate disablement
/// is a normal result, unlike an update which requires fresh approval.
pub(crate) fn transient_notice(message: &str) -> bool {
    let lower = message.to_lowercase();
    !["failed", "could not", "approval", "approve", "not confirmed", "uncertain", "check activation", "dismiss an existing plugin", "subject to desktop permissions"].iter().any(|needle| lower.contains(*needle))
}

fn compact_build_notice(notice: &str) -> String {
    notice.lines().map(|line| {
        let Some((summary, metrics)) = line.split_once(" Build and staging:") else { return line.to_owned(); };
        // Retain meaningful warnings; measurements already live in the source record.
        if metrics.contains("Source provenance could not be saved.") { format!("{} Source provenance could not be saved.", summary.replace(" Previous package retained. Enabled.", "")) }
        else { summary.replace(" Previous package retained. Enabled.", "") }
    }).collect::<Vec<_>>().join("\n")
}

// A bounded best-effort progress stream and separate reliable completion channel.
fn marketplace_task(cancel: Cancel, generation: u64, work: impl FnOnce(Cancel, Box<dyn FnMut(String)>) -> Message + Send + 'static) -> Task<Message> {
    let (mut progress_tx, progress_rx) = mpsc::channel(8);
    let (done_tx, done_rx) = oneshot::channel();
    let worker = std::thread::Builder::new().name("oml-marketplace".into()).spawn(move || {
        let progress = Box::new(move |line| { let _ = progress_tx.try_send(Message::MarketplaceProgress(generation, line)); });
        let message = work(cancel, progress);
        let _ = done_tx.send(message);
    });
    match worker {
        Ok(_) => Task::batch([Task::run(progress_rx, std::convert::identity), Task::perform(async move {
            done_rx.await.unwrap_or_else(|_| Message::MarketplaceLoaded(Err("Marketplace worker stopped; refresh Installed before retrying.".into())))
        }, std::convert::identity)]),
        Err(error) => Task::done(Message::MarketplaceLoaded(Err(error.to_string()))),
    }
}

fn query_plugin_info(manifest: oml_plugin_sdk::manifest::Manifest) -> Task<Message> {
    let (sender, receiver) = oneshot::channel();
    let expected = Box::new(manifest.clone());
    match std::thread::Builder::new().name("oml-plugin-settings-info".into()).spawn(move || {
        let _ = sender.send(crate::plugin_settings::query_info(&manifest));
    }) {
        Ok(_) => Task::perform(async move { receiver.await.unwrap_or_else(|_| Err("Settings worker stopped".into())) }, move |result| Message::PluginInfoLoaded(crate::plugin_settings::InfoResult { manifest: expected.clone(), result })),
        Err(_) => Task::done(Message::PluginInfoLoaded(crate::plugin_settings::InfoResult { manifest: expected, result: Err("Could not start settings worker".into()) })),
    }
}

fn inspect_package(path: String) -> Task<Message> {
    let (sender, receiver) = oneshot::channel();
    match std::thread::Builder::new().name("oml-package-inspect".into()).spawn(move || {
        let result = local_plugins::inspect(std::path::Path::new(path.trim())).map(Box::new).map_err(|e| e.to_string());
        let _ = sender.send(result);
    }) {
        Ok(_) => Task::perform(async move { receiver.await.unwrap_or_else(|_| Err("Inspection worker stopped".into())) }, Message::PackageInspected),
        Err(error) => Task::done(Message::PackageInspected(Err(error.to_string()))),
    }
}

fn operation(work: impl FnOnce() -> Result<String, String> + Send + 'static) -> Task<Message> {
    let (sender, receiver) = oneshot::channel();
    match std::thread::Builder::new().name("oml-manager-save".into()).spawn(move || {
        let result = work();
        let _ = sender.send((read_snapshot(), result));
    }) {
        Ok(_) => Task::perform(async move {
            receiver.await.unwrap_or_else(|_| (failed_snapshot("Save worker stopped".into()), Err("Save outcome unknown; refresh before retrying.".into())))
        }, |(snapshot, result)| Message::Saved(Box::new(snapshot), result)),
        Err(error) => Task::done(Message::Saved(Box::new(failed_snapshot(error.to_string())), Err(error.to_string()))),
    }
}

fn refresh() -> Task<Message> {
    let (sender, receiver) = oneshot::channel();
    match std::thread::Builder::new().name("oml-manager-refresh".into()).spawn(move || { let _ = sender.send(read_snapshot()); }) {
        Ok(_) => Task::perform(async move {
            receiver.await.unwrap_or_else(|_| failed_snapshot("Refresh worker stopped".into()))
        }, |snapshot| Message::Refreshed(Box::new(snapshot))),
        Err(error) => Task::done(Message::Refreshed(Box::new(failed_snapshot(error.to_string())))),
    }
}

fn failed_snapshot(error: String) -> Snapshot {
    Snapshot { preferences: None, theme: None, config_path: None, config_error: Some(error.clone()), connection: Connection::Unavailable(error), login_entry: Err("Unavailable".into()), installed: false, plugins: Err("Not loaded".into()) }
}

fn read_snapshot() -> Snapshot {
    let connection = match Endpoint::for_user().and_then(|endpoint| match endpoint.acquire(false)? {
        Instance::Absent => Ok(Connection::Offline),
        Instance::Existing => endpoint.send(Command::Status).map(|()| Connection::Connected),
        Instance::Primary(_) => unreachable!("client-only endpoint"),
    }) {
        Ok(status) => status,
        Err(error) => Connection::Unavailable(error.to_string()),
    };
    let mut result = Snapshot { preferences: None, theme: None, config_path: None, config_error: None, connection, login_entry: crate::startup::registered().map_err(|e| e.to_string()), installed: crate::startup::installed(), plugins: Err("Not loaded".into()) };
    match Paths::for_user() {
        Ok(paths) => {
            result.plugins = crate::plugin_settings::inspect(&paths);
            result.config_path = Some(paths.preferences().display().to_string());
            match Preferences::load(&paths) {
                Ok(prefs) => {
                    match LauncherTheme::from_preference(&prefs.appearance.theme) {
                        Ok(theme) => result.theme = Some(theme),
                        Err(error) => result.config_error = Some(error),
                    }
                    result.preferences = Some(prefs);
                }
                Err(error) => result.config_error = Some(error.to_string()),
            }
        }
        Err(error) => result.config_error = Some(error.to_string()),
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marketplace_review_can_start_in_matching_details_without_navigation() {
        let id = "org.example.calculator";
        assert!(marketplace_target(Page::PluginDetail, Some(id), false, id));
        assert!(!marketplace_target(Page::PluginDetail, Some(id), true, id));
        assert!(!marketplace_target(Page::PluginDetail, Some("org.example.other"), false, id));
        for page in [Page::Discover, Page::Installed, Page::ExtensionUpdates] {
            assert!(marketplace_target(page, None, false, id));
        }
        assert!(!marketplace_target(Page::Installation, None, false, id));
        assert!(!marketplace_target(Page::General, None, false, id));
    }
    #[test]
    fn ordinary_notices_expire_on_every_completion_page() {
        for message in ["Plugin removed. Settings retained.", "Calculator installed and enabled.", "Calculator updated to 0.1.1."] { assert!(transient_notice(message)); }
        for message in ["Automatic enable failed: permission denied", "Disabled; enable to approve capabilities.", "Source provenance could not be saved."] { assert!(!transient_notice(message)); }
    }
    #[test]
    fn build_notices_hide_metrics_but_keep_warnings() {
        assert_eq!(super::compact_build_notice("Calculator updated to 0.1.1. Previous package retained. Enabled. Build and staging: 4.32s · 695904 bytes."), "Calculator updated to 0.1.1.");
        let warning = super::compact_build_notice("Calculator updated. Disabled; enable to approve capabilities. Build and staging: 4.32s · 695904 bytes. Source provenance could not be saved.");
        assert!(warning.contains("Disabled; enable to approve capabilities."));
        assert!(warning.contains("Source provenance could not be saved."));
    }

    #[test]
    fn developer_page_is_only_in_opt_in_builds() {
        assert_eq!(Area::System.pages().iter().any(|page| page.label() == "Performance Lab"), cfg!(feature = "dev-tools"));
        assert_eq!(Area::System.pages().iter().any(|page| page.label() == "Components"), cfg!(feature = "dev-tools"));
    }
    #[test]
    fn every_page_belongs_to_its_navigation_area() {
        for area in Area::ALL {
            for page in area.pages() { assert_eq!(page.area(), area); }
        }
    }
}

/// Convert an unmodified logical key to the existing global-hotkey syntax.
/// Modifier-only and unsupported key presses leave the recorder listening.
fn recorded_shortcut(key: &iced::keyboard::Key, modifiers: iced::keyboard::Modifiers) -> Option<String> {
    use iced::keyboard::{Key, key::Named};
    if !(modifiers.control() || modifiers.alt() || modifiers.logo()) { return None; }
    let key = match key {
        Key::Character(value) if value.len() == 1 && value.as_bytes()[0].is_ascii_alphanumeric() => value.to_ascii_lowercase(),
        Key::Named(Named::Space) => "space".into(),
        Key::Named(Named::Enter) => "enter".into(),
        Key::Named(Named::Tab) => "tab".into(),
        Key::Named(Named::ArrowUp) => "arrowup".into(),
        Key::Named(Named::ArrowDown) => "arrowdown".into(),
        Key::Named(Named::ArrowLeft) => "arrowleft".into(),
        Key::Named(Named::ArrowRight) => "arrowright".into(),
        _ => return None,
    };
    let mut parts = Vec::new();
    if modifiers.control() { parts.push("ctrl"); }
    if modifiers.alt() { parts.push("alt"); }
    if modifiers.shift() { parts.push("shift"); }
    if modifiers.logo() { parts.push("super"); }
    parts.push(&key);
    Some(parts.join("+"))
}

#[cfg(test)]
mod shortcut_recording_tests {
    use super::*;
    use iced::keyboard::{Key, Modifiers, key::Named};
    #[test]
    fn records_only_supported_modified_keys() {
        assert_eq!(recorded_shortcut(&Key::Named(Named::Space), Modifiers::CTRL | Modifiers::SHIFT).as_deref(), Some("ctrl+shift+space"));
        assert_eq!(recorded_shortcut(&Key::Character("c".into()), Modifiers::CTRL | Modifiers::LOGO).as_deref(), Some("ctrl+super+c"));
        assert!(recorded_shortcut(&Key::Named(Named::Space), Modifiers::SHIFT).is_none());
        assert!(recorded_shortcut(&Key::Named(Named::Escape), Modifiers::CTRL).is_none());
        assert_eq!(recorded_shortcut(&Key::Character("K".into()), Modifiers::ALT | Modifiers::SHIFT).as_deref(), Some("alt+shift+k"));
    }
}
