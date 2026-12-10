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
            Self::Extensions => &[Page::Discover, Page::Installed, Page::Installation],
            Self::System => &[Page::Diagnostics, #[cfg(feature = "dev-tools")] Page::Developer, Page::Updates, Page::About],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page { General, Appearance, Shortcuts, Search, Discover, Installed, Installation, Diagnostics, #[cfg(feature = "dev-tools")] Developer, Updates, About }

impl Page {
    pub fn area(self) -> Area {
        match self {
            Self::General | Self::Appearance | Self::Shortcuts | Self::Search => Area::Preferences,
            Self::Discover | Self::Installed | Self::Installation => Area::Extensions,
            Self::Diagnostics | Self::Updates | Self::About => Area::System,
            #[cfg(feature = "dev-tools")] Self::Developer => Area::System,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General", Self::Appearance => "Appearance", Self::Shortcuts => "Shortcuts", Self::Search => "Search",
            Self::Discover => "Discover", Self::Installed => "Installed", Self::Installation => "Installation",
            Self::Diagnostics => "Diagnostics", Self::Updates => "Updates", Self::About => "About",
            #[cfg(feature = "dev-tools")] Self::Developer => "Developer",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::General => "≡", Self::Appearance => "◐", Self::Shortcuts => "⌘", Self::Search => "⌕",
            Self::Discover => "◇", Self::Installed => "▤", Self::Installation => "↓", Self::Diagnostics => "∿", Self::Updates => "↻", Self::About => "ⓘ",
            #[cfg(feature = "dev-tools")] Self::Developer => "⌁",
        }
    }
    pub fn heading(self) -> &'static str {
        match self {
            Self::General => "Make it yours.", Self::Appearance => "Your desktop. Your style.", Self::Shortcuts => "At your fingertips.", Self::Search => "Find things faster.",
            Self::Discover => "Beyond the basics.", Self::Installed => "Your extensions.", Self::Installation => "Install your way.", Self::Diagnostics => "Small by design.", Self::Updates => "Stay up to date.", Self::About => "One More Launcher",
            #[cfg(feature = "dev-tools")] Self::Developer => "Performance lab",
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
    MarketplaceSelect(String), MarketplaceCancelReview, MarketplaceInstall(String),
    MarketplaceProgress(u64, String), MarketplaceFinished(Box<Snapshot>, Result<String, String>),
    MarketplaceCancel, MarketplaceClearCache, MarketplaceConfirmClearCache, MarketplaceCancelClearCache,
    PackagePath(String), InspectPackage, PackageInspected(Result<Box<Preview>, String>), InstallPackage,
    RequestPluginChange(String, Change), CancelPluginChange, ConfirmPluginChange(String, Change),
    SelectPlugin(String), PluginSetting(String, String, String), PluginDefaults, SavePluginSettings,
    Navigate(Page), Activate(Page), Opened(window::Id), Closed(window::Id), Refresh,
    Refreshed(Box<Snapshot>), IpcFailed(String),
    Edit(Edit), ShortcutInput(String), ThemeInput(String), SaveShortcut, SaveTheme,
    ConfirmReset, CancelReset, ResetHistory,
    StartLauncher, StartOnboarding, OnboardingNext, OnboardingBack, FinishOnboarding,
    Saved(Box<Snapshot>, Result<String, String>),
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
    pub marketplace_progress: String,
    pub marketplace_cancel: Option<Cancel>,
    pub marketplace_clear_confirm: bool,
    marketplace_generation: u64,
    pub selected_plugin: Option<String>,
    pub plugin_draft: crate::plugin_settings::Draft,
    pub package_path: String,
    pub package_preview: Option<Box<Preview>>,
    pub pending_plugin_change: Option<(String, Change)>,
    #[cfg(feature = "dev-tools")] pub developer: crate::developer::State,
    pub theme: LauncherTheme,
    pub dark: LauncherTheme,
    pub light: LauncherTheme,
    pub snapshot: Snapshot,
    pub refreshing: bool,
    pub saving: bool,
    pub shortcut_input: String,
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
        .subscription(|_: &App| Subscription::batch([
            window::close_events().map(Message::Closed),
            window::close_requests().map(Message::Closed),
        ]))
        .run()
}

impl App {
    fn boot(page: Page, listener: &UnixListener, start_launcher: bool) -> (Self, Task<Message>) {
        let (mut sender, receiver) = mpsc::channel(16);
        let worker = listener.try_clone().and_then(|listener| std::thread::Builder::new().name("oml-manager-ipc".into()).spawn(move || {
            if let Err(error) = ipc::serve(listener, |command| {
                let page = match command {
                    Command::ShowSettings => Page::General,
                    Command::ShowMarketplace => Page::Discover,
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
            page, marketplace: None, marketplace_review: None, marketplace_progress: String::new(),
            marketplace_cancel: None, marketplace_clear_confirm: false, marketplace_generation: 0, selected_plugin: None, plugin_draft: Default::default(), package_path: String::new(), package_preview: None, pending_plugin_change: None, theme: dark.clone(), dark, light,
            #[cfg(feature = "dev-tools")] developer: crate::developer::State::default(),
            snapshot: Snapshot { preferences: None, theme: None, config_path: None, config_error: None, connection: Connection::Checking, login_entry: Err("Checking…".into()), installed: false, plugins: Err("Not loaded".into()) },
            refreshing: true, saving: false, shortcut_input: String::new(), theme_input: String::new(),
            confirm_reset: false, notice: None, close_pending: false, onboarding: None, first_refresh: true, start_launcher, finishing_onboarding: false, ipc_error: None, id,
        };
        if let Err(error) = worker { app.ipc_error = Some(error.to_string()); }
        (app, Task::batch([Task::run(receiver, std::convert::identity), open.map(Message::Opened), refresh()]))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            #[cfg(feature = "dev-tools")]
            Message::SampleResources if !self.developer.busy => return self.developer.run(false),
            #[cfg(feature = "dev-tools")]
            Message::RunBenchmark if !self.developer.busy => return self.developer.run(true),
            #[cfg(feature = "dev-tools")]
            Message::DeveloperCopy(benchmark) => return iced::clipboard::write(if benchmark { self.developer.benchmark.clone() } else { self.developer.resources.clone() }),
            #[cfg(feature = "dev-tools")]
            Message::DeveloperFinished(benchmark, result) => self.developer.finish(benchmark, result),
            Message::MarketplaceRefresh if !self.saving && !self.refreshing && self.page == Page::Discover => {
                self.marketplace_review = None;
                self.marketplace_clear_confirm = false;
                self.notice = None;
                self.marketplace_progress = "Fetching official source catalogue…".into();
                let (cancel, generation) = self.start_marketplace();
                return marketplace_task(cancel, generation, |cancel, progress| {
                    Message::MarketplaceLoaded(marketplace::discover(&cancel, progress).map_err(|error| error.to_string()))
                });
            }
            Message::MarketplaceLoaded(result) => {
                self.saving = false;
                self.marketplace_cancel = None;
                self.marketplace_progress.clear();
                match result {
                    Ok(catalogue) => self.marketplace = Some(catalogue),
                    Err(error) => self.notice = Some(Err(error)),
                }
                if self.close_pending { return iced::exit(); }
            }
            Message::MarketplaceSelect(id) if !self.saving && !self.refreshing && self.page == Page::Discover => {
                if self.marketplace.as_ref().is_some_and(|c| c.offers.iter().any(|o| o.manifest.id == id)) {
                    self.marketplace_review = Some(id);
                    self.marketplace_clear_confirm = false;
                    self.notice = None;
                }
            }
            Message::MarketplaceCancelReview => self.marketplace_review = None,
            Message::MarketplaceInstall(id) if !self.saving && !self.refreshing && self.page == Page::Discover && self.marketplace_review.as_ref() == Some(&id) => {
                let Some(catalogue) = self.marketplace.clone() else { return Task::none(); };
                self.marketplace_review = None;
                self.notice = None;
                self.marketplace_progress = "Preparing source build…".into();
                self.selected_plugin = Some(id.clone());
                let (cancel, generation) = self.start_marketplace();
                return marketplace_task(cancel, generation, move |cancel, progress| {
                    let result = marketplace::build_install(&catalogue, &id, &cancel, progress).map_err(|error| error.to_string());
                    Message::MarketplaceFinished(Box::new(read_snapshot()), result)
                });
            }
            Message::MarketplaceProgress(generation, progress) if self.marketplace_cancel.is_some() && self.marketplace_generation == generation => self.marketplace_progress = progress,
            Message::MarketplaceFinished(snapshot, result) => {
                self.saving = false;
                self.marketplace_cancel = None;
                self.marketplace_progress.clear();
                if result.is_ok() { self.page = Page::Installed; }
                self.notice = Some(result);
                self.install_snapshot(*snapshot);
                if self.close_pending { return iced::exit(); }
            }
            Message::MarketplaceCancel => {
                if let Some(cancel) = &self.marketplace_cancel { cancel.store(true, Ordering::Release); }
            }
            Message::MarketplaceClearCache if !self.saving && !self.refreshing && self.page == Page::Discover => {
                self.marketplace_clear_confirm = true;
                self.marketplace_review = None;
            }
            Message::MarketplaceCancelClearCache => self.marketplace_clear_confirm = false,
            Message::MarketplaceConfirmClearCache if !self.saving && !self.refreshing && self.marketplace_clear_confirm && self.page == Page::Discover => {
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
            Message::InstallPackage if !self.saving && !self.refreshing && self.page == Page::Installation => {
                let Some(preview) = self.package_preview.take() else { return Task::none(); };
                self.selected_plugin = Some(preview.manifest.id.clone());
                self.page = Page::Installed;
                self.saving = true;
                self.notice = None;
                return operation(move || local_plugins::install_for_user(&preview));
            }
            Message::RequestPluginChange(id, change) if !self.saving && !self.refreshing && self.page == Page::Installed && self.selected_plugin.as_ref() == Some(&id) => {
                self.pending_plugin_change = Some((id, change));
            }
            Message::CancelPluginChange => self.pending_plugin_change = None,
            Message::ConfirmPluginChange(id, change) if !self.saving && !self.refreshing && self.page == Page::Installed && self.selected_plugin.as_ref() == Some(&id) && self.pending_plugin_change.as_ref() == Some(&(id.clone(), change)) => {
                let Some(manifest) = self.plugin_entry().and_then(|entry| entry.manifest.as_ref().ok()).cloned() else { return Task::none(); };
                self.pending_plugin_change = None;
                self.saving = true;
                self.notice = None;
                return operation(move || local_plugins::change_for_user(&manifest, change));
            }
            Message::SelectPlugin(id) if !self.saving && !self.refreshing => {
                self.pending_plugin_change = None;
                self.selected_plugin = Some(id);
                self.reset_plugin_draft();
                self.notice = None;
            }
            Message::PluginSetting(plugin, id, value) if !self.saving && !self.refreshing && self.page == Page::Installed && self.selected_plugin.as_ref() == Some(&plugin) => {
                if let Some(current) = self.plugin_draft.get_mut(&id) { *current = value; }
            }
            Message::PluginDefaults if !self.saving && !self.refreshing && self.page == Page::Installed => {
                if let Some(entry) = self.plugin_entry() && let Ok(manifest) = &entry.manifest {
                    let defaults = manifest.settings.iter().map(|field| (field.id.clone(), field.default.clone())).collect();
                    self.plugin_draft = crate::plugin_settings::draft(&defaults);
                }
            }
            Message::SavePluginSettings if !self.saving && !self.refreshing && self.page == Page::Installed => {
                let Some(entry) = self.plugin_entry() else { return Task::none(); };
                let (Ok(manifest), Ok(expected)) = (&entry.manifest, &entry.values) else { return Task::none(); };
                match crate::plugin_settings::parse(manifest, &self.plugin_draft) {
                    Ok(values) => {
                        let (manifest, expected) = (manifest.clone(), expected.clone());
                        self.saving = true;
                        self.notice = None;
                        return operation(move || crate::plugin_settings::save(&manifest, &expected, &values));
                    }
                    Err(error) => self.notice = Some(Err(error)),
                }
            }
            Message::Navigate(page) => { self.marketplace_review = None; self.marketplace_clear_confirm = false; self.page = page; self.confirm_reset = false; self.pending_plugin_change = None; }
            Message::Activate(page) => {
                if page == Page::Discover && !self.saving { self.onboarding = None; }
                self.marketplace_review = None;
                self.marketplace_clear_confirm = false;
                self.page = page;
                self.confirm_reset = false;
                self.pending_plugin_change = None;
                return Task::batch([window::minimize(self.id, false), window::gain_focus(self.id)]);
            }
            Message::Opened(id) if id == self.id => return window::gain_focus(id),
            Message::Closed(id) if id == self.id => {
                if self.saving {
                    self.close_pending = true;
                    if let Some(cancel) = &self.marketplace_cancel { cancel.store(true, Ordering::Release); }
                }
                else { return iced::exit(); }
            }
            Message::Refresh if !self.refreshing && !self.saving => {
                self.refreshing = true;
                self.snapshot.connection = Connection::Checking;
                return refresh();
            }
            Message::Refreshed(snapshot) => {
                self.refreshing = false;
                self.install_snapshot(*snapshot);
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
            Message::ShortcutInput(value) if self.editable() => self.shortcut_input = value,
            Message::ThemeInput(value) if self.editable() => self.theme_input = value,
            Message::SaveShortcut => return self.edit(Edit::Shortcut(self.shortcut_input.clone())),
            Message::SaveTheme => return self.edit(Edit::Theme(self.theme_input.clone())),
            Message::ConfirmReset if self.editable() => self.confirm_reset = true,
            Message::CancelReset => self.confirm_reset = false,
            Message::ResetHistory if self.editable() && self.confirm_reset => {
                self.confirm_reset = false;
                self.saving = true;
                self.notice = None;
                return operation(preferences::reset_history);
            }
            Message::Saved(snapshot, result) => {
                self.saving = false;
                if self.finishing_onboarding {
                    self.finishing_onboarding = false;
                    if result.is_ok() { self.onboarding = None; self.page = Page::General; }
                }
                self.notice = Some(result);
                self.install_snapshot(*snapshot);
                if self.close_pending { return iced::exit(); }
            }
            _ => {}
        }
        Task::none()
    }

    fn start_marketplace(&mut self) -> (Cancel, u64) {
        self.saving = true;
        self.marketplace_generation = self.marketplace_generation.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.marketplace_cancel = Some(cancel.clone());
        (cancel, self.marketplace_generation)
    }

    pub fn editable(&self) -> bool {
        !self.refreshing && !self.saving && self.snapshot.preferences.is_some()
    }

    fn install_snapshot(&mut self, snapshot: Snapshot) {
        if let Some(theme) = &snapshot.theme { self.theme = theme.clone(); }
        if let Some(prefs) = &snapshot.preferences {
            self.shortcut_input = prefs.shortcuts.toggle_launcher.clone();
            self.theme_input = prefs.appearance.theme.clone();
        }
        self.snapshot = snapshot;
        self.pending_plugin_change = None;
        self.reset_plugin_draft();
    }

    pub fn plugin_entry(&self) -> Option<&crate::plugin_settings::Entry> {
        let id = self.selected_plugin.as_ref()?;
        self.snapshot.plugins.as_ref().ok()?.iter().find(|entry| &entry.id == id)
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
    fn developer_page_is_only_in_opt_in_builds() {
        assert_eq!(Area::System.pages().iter().any(|page| page.label() == "Developer"), cfg!(feature = "dev-tools"));
    }
    #[test]
    fn every_page_belongs_to_its_navigation_area() {
        for area in Area::ALL {
            for page in area.pages() { assert_eq!(page.area(), area); }
        }
    }
}
