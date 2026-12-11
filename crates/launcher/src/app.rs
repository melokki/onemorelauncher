use crate::activation::{ActivationIndex, Trigger};
use crate::actions::{Palette, PaletteKind, Target};
use crate::{history::HistoryStore, icons::IconCache, theme::LauncherTheme};
use crate::{plugins::{self, PluginReply, PluginSearch}, view, window_layout};
use oml_platform::ipc::{Incoming, PluginActivation};
use oml_plugin_sdk::{presentation::GridControlKind, protocol::Outcome};
use iced::futures::channel::{mpsc, oneshot};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Id, operation};
use iced::{Element, Event, Size, Subscription, Task, Theme, event, mouse, window};
use oml_config::{Paths, Preferences};
use oml_core::{Search, VISIBLE_RESULTS};
use oml_platform::icons::{self, IconPixels};
use oml_platform::{Command, ipc::Reply, applications::{self, Catalogue}, manager, tray};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum Notice {
    Info(String),
    Error(String),
}

impl Notice {
    pub fn text(&self) -> &str {
        match self {
            Self::Info(text) | Self::Error(text) => text,
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

pub const SEARCH_ID: &str = "launcher-search";
pub const GRID_JUMP_ID: &str = "grid-date-jump";
pub const GRID_PREVIEW_SCROLL_ID: &str = "grid-preview-scroll";
pub const RICH_SCROLL_ID: &str = "launcher-rich-results";
const SCAN_TTL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub enum Message {
    Command(Command),
    PluginOpen(PluginActivation),
    #[cfg(target_os = "macos")]
    PluginShortcut(String, String),
    ActivationLoaded(window::Id, Result<ActivationIndex, String>),
    PluginResults(u64, Result<PluginReply, String>),
    PluginInvokeRow(u64, String),
    OpenFilter(u64, String),
    FilterShortcut(window::Id),
    PluginInvoked(u64, Result<Outcome, String>),
    PluginsStopped,
    InitializeDesktop,
    TrayAction(tray::Action),
    ManagerFinished(Result<(), String>),
    ReloadConfig(std::sync::mpsc::SyncSender<bool>),
    ResetHistory(std::sync::mpsc::SyncSender<bool>),
    Opened(window::Id),
    ResizeFinished(window::Id),
    Closed(window::Id),
    Focused(window::Id),
    Unfocused(window::Id),
    IpcFailed(String),
    Dismiss(window::Id),
    QueryChanged(String),
    MoveUp(window::Id),
    MoveDown(window::Id),
    GridMove(window::Id, i32),
    GridSelect(u64, String),
    GridKey(window::Id, GridControlKind),
    GridControl(u64, GridControlKind),
    GridRecoveryInvoke(u64),
    GridRecoveryRefresh(u64),
    GridRecoveryKey(window::Id, bool),
    GridRecoveryTick(Instant, bool),
    GridJumpKey(window::Id),
    GridJumpOpen(u64),
    GridJumpInput(u64, String),
    GridJumpYear(u64, i32),
    GridJumpMonth(u64, u32),
    GridJumpSubmit(u64),
    GridJumpClose(u64),
    Scroll(window::Id, mouse::ScrollDelta),
    RichScrolled(window::Id, u64, f32, f32),
    IconLoaded(PathBuf, Duration, Result<Option<IconPixels>, String>),
    Activate(window::Id),
    ToggleActions(window::Id),
    Escape(window::Id),
    PluginBack(window::Id),
    ChooseAction(u64, usize),
    ClosePalette(u64),
    OverlayScrollCaptured,
    UrlOpened(u64, Result<(), String>),
    ActivateRow(PathBuf),
    ApplicationsLoaded(Result<(Catalogue, Duration, Instant), String>),
    LaunchFinished(window::Id, PathBuf, Result<(), String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowState {
    Hidden,
    Opening(window::Id),
    Visible(window::Id),
    Closing(window::Id),
}

struct App {
    search: Search,
    palette: Option<Palette>,
    palette_token: u64,
    plugins: PluginSearch,
    activation_index: ActivationIndex,
    activation_scanning: bool,
    pending_activation: Option<PluginActivation>,
    command_view: Option<(String, String)>,
    quitting: bool,
    paths: Paths,
    preferences: Preferences,
    history_store: HistoryStore,
    record_pending_launch: bool,
    icons: IconCache,
    icons_pending: bool,
    scroll_pixels: f32,
    rich_viewport: window_layout::RichViewport,
    theme: LauncherTheme,
    window: WindowState,
    requested_height: u16,
    requested_width: f32,
    resize_pending: bool,
    #[cfg(feature = "dev-tools")]
    query_started: Option<Instant>,
    wants_window: bool,
    metrics: bool,
    open_requested_at: Option<Instant>,
    focus_requested_at: Option<Instant>,
    has_focus: bool,
    scanning: bool,
    last_scan: Option<Instant>,
    scan_started: Option<Instant>,
    launching: Option<window::Id>,
    notice: Option<Notice>,
    tray: Option<tray::TrayIcon>,
    #[cfg(target_os = "macos")]
    hotkey: Option<oml_platform::Hotkey>,
    #[cfg(target_os = "macos")]
    hotkey_override: bool,
}

pub fn run(
    theme: LauncherTheme,
    metrics: bool,
    visible: bool,
    listener: UnixListener,
    hotkey: (Option<String>, bool),
    paths: Paths,
    preferences: Preferences,
) -> iced::Result {
    iced::daemon(
        move || App::boot(theme.clone(), metrics, visible, &listener, (hotkey.0.as_deref(), hotkey.1), paths.clone(), preferences.clone()),
        App::update,
        App::view,
    )
    .title(|_: &App, _: window::Id| String::from("One More Launcher"))
    .theme(App::theme)
    .style(|app, _| iced::theme::Style {
        // On macOS the compositor clips the opaque backing surface. Fill
        // beneath the antialiased panel border so no black fringe survives.
        background_color: if cfg!(target_os = "macos") {
            app.theme.palette.background
        } else {
            iced::Color::TRANSPARENT
        },
        text_color: app.theme.palette.foreground,
    })
    .subscription(App::subscription)
    .run()
}

/// Shape only this launcher window, on Iced's window event thread. No timers,
/// retained native handles, or renderer changes.
fn native_window_shape(id: window::Id) -> Task<Message> {
    #[cfg(target_os = "macos")]
    {
        window::run(id, |handle| {
            if let Err(error) = oml_platform::window_shape::round_launcher_window(
                handle,
                f64::from(window_layout::RADIUS),
            ) {
                eprintln!("Cannot round native launcher window: {error}");
            }
        }).discard()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = id;
        Task::none()
    }
}

impl App {
    fn boot(
        theme: LauncherTheme,
        metrics: bool,
        visible: bool,
        listener: &UnixListener,
        hotkey: (Option<&str>, bool),
        paths: Paths,
        preferences: Preferences,
    ) -> (Self, Task<Message>) {
        let (hotkey, hotkey_override) = hotkey;
        let (sender, receiver) = mpsc::channel(32);
        let ipc_sender = sender.clone();
        let tray_sender = std::sync::Mutex::new(sender.clone());
        tray::install_handlers(move |action| {
            match tray_sender.lock() {
                Ok(mut sender) => {
                    if sender.try_send(Message::TrayAction(action)).is_err() {
                        eprintln!("Tray command queue unavailable");
                    }
                }
                Err(_) => eprintln!("Tray command queue unavailable"),
            }
        });
        let worker = listener.try_clone().and_then(|listener| {
            std::thread::Builder::new().name("oml-ipc".into()).spawn(move || {
                let mut sender = ipc_sender;
                if let Err(error) = oml_platform::ipc::serve_requests(listener, |request| {
                    let command = match request {
                        Incoming::Command(command) => command,
                        Incoming::Plugin(activation) => {
                            if plugins::validate_activation(&activation).is_err() { return Reply::Rejected; }
                            return Reply::from(sender.try_send(Message::PluginOpen(activation)).is_ok());
                        }
                    };
                    if matches!(command, Command::ShowSettings | Command::ShowMarketplace | Command::ShowAbout) {
                        return Reply::Rejected;
                    }
                    if matches!(command, Command::ReloadConfig | Command::ApplyPreferences | Command::ResetHistory | Command::ClearUsageHistory) {
                        let (ack, reply) = std::sync::mpsc::sync_channel(1);
                        let message = if matches!(command, Command::ReloadConfig | Command::ApplyPreferences) { Message::ReloadConfig(ack) } else { Message::ResetHistory(ack) };
                        if sender.try_send(message).is_err() { return Reply::Rejected; }
                        reply.recv_timeout(Duration::from_millis(1500)).map_or(Reply::Unknown, Reply::from)
                    } else { Reply::from(sender.try_send(Message::Command(command)).is_ok()) }
                }) {
                    eprintln!("IPC listener failed: {error}");
                    let _ = sender.try_send(Message::IpcFailed(error.to_string()));
                }
            })
        });
        #[cfg(target_os = "macos")]
        let hotkey = hotkey.and_then(|shortcut| {
            // Initialize on Iced's GUI thread and retain the manager in App.
            // Callback sends into the bounded command queue, never into UI state.
            let sender = std::sync::Mutex::new(sender);
            match oml_platform::Hotkey::new(move |target| {
                let message = match target {
                    oml_platform::HotkeyTarget::Launcher => Message::Command(Command::Toggle),
                    oml_platform::HotkeyTarget::Plugin { plugin, command } => Message::PluginShortcut(plugin, command),
                };
                match sender.lock() {
                    Ok(mut sender) => {
                        if sender.try_send(message).is_err() {
                            eprintln!("Hotkey command queue unavailable");
                        }
                    }
                    Err(_) => eprintln!("Hotkey command queue unavailable"),
                }
            }) {
                Ok(mut manager) => {
                    match manager.replace_all(shortcut, &[]) {
                        Ok(()) => println!("Global shortcut: {shortcut}"),
                        Err(error) => eprintln!("Cannot register {shortcut}: {error}. Choose another shortcut in Manager."),
                    }
                    if !hotkey_override && let Err(error) = manager.replace_all(shortcut, &plugin_shortcuts(&paths, &preferences)) {
                        eprintln!("Plugin shortcut registration failed: {error}. Main shortcut retained if available.");
                    }
                    Some(manager)
                }
                Err(error) => {
                    eprintln!("Cannot register {shortcut}: {error}. Use the toggle command or restart with --hotkey.");
                    None
                }
            }
        });
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (hotkey, hotkey_override);
            drop(sender);
            println!("Bind oml toggle to a shortcut in your desktop settings.");
        }
        let (history_store, history) = HistoryStore::open();
        if metrics { println!("[metrics] usage history: {} entries", history.len()); }
        let mut search = Search::with_usage(history);
        search.set_personalized_ranking(preferences.search.personalized_ranking);
        let mut app = Self {
            search,
            palette: None,
            palette_token: 0,
            plugins: PluginSearch::default(),
            activation_index: ActivationIndex::default(),
            activation_scanning: false,
            pending_activation: None,
            command_view: None,
            quitting: false,
            paths,
            preferences,
            history_store,
            record_pending_launch: false,
            icons: IconCache::default(),
            icons_pending: false,
            scroll_pixels: 0.0,
            rich_viewport: window_layout::RichViewport::default(),
            theme,
            window: WindowState::Hidden,
            requested_height: window_layout::FULL_HEIGHT,
            requested_width: window_layout::WIDTH,
            resize_pending: false,
            #[cfg(feature = "dev-tools")]
            query_started: None,
            wants_window: visible,
            metrics,
            open_requested_at: None,
            focus_requested_at: None,
            has_focus: false,
            scanning: false,
            last_scan: None,
            scan_started: None,
            launching: None,
            notice: None,
            tray: None,
            #[cfg(target_os = "macos")]
            hotkey,
            #[cfg(target_os = "macos")]
            hotkey_override,
        };
        let task = match worker {
            Ok(worker) => {
                // The worker blocks on the local socket for the process lifetime.
                drop(worker);
                let scan = app.refresh_if_stale();
                Task::batch([Task::run(receiver, std::convert::identity), Task::done(Message::InitializeDesktop), scan, app.reconcile()])
            }
            Err(error) => Task::done(Message::IpcFailed(error.to_string())),
        };
        (app, task)
    }

    fn reconcile(&mut self) -> Task<Message> {
        match (self.window, self.wants_window) {
            (WindowState::Hidden, true) => {
                self.palette = None;
                self.plugins.clear();
                self.activation_index = ActivationIndex::default();
                self.search.reset();
                self.scroll_pixels = 0.0;
                self.notice = None;
                let refresh = self.refresh_if_stale();
                self.has_focus = false;
                let now = (self.metrics || cfg!(feature = "dev-tools")).then(Instant::now);
                self.open_requested_at = now;
                self.focus_requested_at = now;
                self.requested_height = window_layout::FULL_HEIGHT;
                self.requested_width = window_layout::WIDTH;
                self.resize_pending = false;
                #[cfg(feature = "dev-tools")]
                { self.query_started = None; }
                let (id, task) = window::open(window::Settings {
                    size: Size::new(window_layout::WIDTH, f32::from(self.requested_height)),
                    transparent: true,
                    position: window::Position::Centered,
                    decorations: false,
                    resizable: false,
                    level: window::Level::AlwaysOnTop,
                    exit_on_close_request: false,
                    ..window::Settings::default()
                });
                self.window = WindowState::Opening(id);
                Task::batch([task.map(Message::Opened), refresh])
            }
            (WindowState::Visible(id), false) => {
                self.palette = None;
                self.plugins.clear();
                self.pending_activation = None;
                self.window = WindowState::Closing(id);
                window::close(id)
            }
            _ => Task::none(),
        }
    }

    fn is_visible(&self, id: window::Id) -> bool {
        self.window == WindowState::Visible(id)
    }

    fn dismiss(&mut self) -> Task<Message> {
        self.palette = None;
        self.wants_window = false;
        self.plugins.clear();
        self.activation_index = ActivationIndex::default();
        self.pending_activation = None;
        self.command_view = None;
        self.reconcile()
    }

    fn refresh_activation(&mut self, id: window::Id) -> Task<Message> {
        if self.activation_scanning { return Task::none(); }
        self.activation_scanning = true;
        let paths = self.paths.clone();
        background("oml-activation-index", move || {
            #[cfg(feature = "dev-tools")]
            let started = Instant::now();
            let result = ActivationIndex::load(&paths);
            #[cfg(feature = "dev-tools")]
            oml_platform::ipc::record_developer_metrics(|snapshot| snapshot.activation_index_ms = Some(started.elapsed().as_secs_f64() * 1000.0));
            result
        }, move |result| Message::ActivationLoaded(id, result))
    }

    fn refresh_if_stale(&mut self) -> Task<Message> {
        if self.scanning || self.last_scan.is_some_and(|last| last.elapsed() < SCAN_TTL) {
            return Task::none();
        }
        self.scanning = true;
        self.scan_started = Some(Instant::now());
        background("oml-discovery", || {
            let started = Instant::now();
            let catalogue = applications::discover();
            let finished = Instant::now();
            Ok((catalogue, finished.duration_since(started), finished))
        }, Message::ApplicationsLoaded)
    }

    fn palette_overlay(&self) -> Option<&Palette> {
        self.palette.as_ref().filter(|palette| self.plugins.active.is_some()
            && self.plugins.rich_view && palette.kind.overlays_schedule())
    }

    fn toggle_actions(&mut self) -> Task<Message> {
        if self.palette.take().is_some() { return operation::focus(Id::new(SEARCH_ID)); }
        if self.plugins.grid_view || self.launching.is_some() || self.plugins.busy || self.plugins.reply.as_ref().and_then(|reply| reply.list.as_ref()).is_some_and(|list| list.status.is_some()) { return Task::none(); }
        self.palette_token = self.palette_token.wrapping_add(1);
        self.palette = if self.plugins.active.is_some() {
            self.plugins.reply.as_ref().and_then(|reply| reply.items.get(self.plugins.selected))
                .map(|item| {
                    let palette = Palette::plugin(self.palette_token, self.plugins.generation(), item)
                        .with_fields(self.plugins.reply.as_ref().and_then(|reply| reply.list.as_ref()), &item.id);
                    if self.plugins.rich_view { palette.with_details(self.plugins.generation()) } else { palette }
                })
        } else {
            self.search.selected().map(|entry| Palette::application(self.palette_token, entry.name.clone(), entry.path.clone()))
        };
        Task::none()
    }

    fn choose_action(&mut self, token: u64, index: usize) -> Task<Message> {
        let Some(target) = self.palette.as_ref().and_then(|palette| palette.target(token, index)) else { return Task::none(); };
        if let Target::Details { generation } = &target {
            if *generation == self.plugins.generation() && let Some(palette) = &mut self.palette {
                self.palette_token = self.palette_token.wrapping_add(1);
                palette.token = self.palette_token;
                palette.show_details();
            }
            return Task::none();
        }
        self.palette = None;
        let effect = match target {
            Target::Filter { generation, id, option } => self.plugins.select_filter(generation, &id, &option, &self.paths),
            Target::Application(path) if self.plugins.active.is_none() && self.has_application(&path) => self.launch_path(path),
            Target::CopyPath(path) if self.plugins.active.is_none() && self.has_application(&path) => {
                if let Some(value) = path.to_str() { self.notice = Some(Notice::Info("Copy path requested".into())); iced::clipboard::write(value.to_owned()) }
                else { self.notice = Some(Notice::Error("Application path is not valid UTF-8".into())); Task::none() }
            }
            Target::Plugin { generation, result, action } => self.plugins.invoke_action(Some((generation, result)), Some(&action)),
            _ => Task::none(),
        };
        Task::batch([effect, operation::focus(Id::new(SEARCH_ID))])
    }

    fn open_filter(&mut self, generation: u64, id: &str) -> Task<Message> {
        if self.palette.is_some() || !self.plugins.filters_interactive() || self.command_view.is_none() || generation != self.plugins.generation() { return Task::none(); }
        if let Some(filter) = self.plugins.reply.as_ref().and_then(|reply| reply.list.as_ref())
            .and_then(|list| list.filters.iter().find(|filter| filter.id == id)) {
            self.palette_token = self.palette_token.wrapping_add(1);
            self.palette = Some(Palette::filter(self.palette_token, generation, filter));
        }
        Task::none()
    }

    fn has_application(&self, path: &std::path::Path) -> bool {
        (0..self.search.result_count()).any(|i| self.search.result(i).is_some_and(|entry| entry.path.as_path() == path))
    }

    fn activate_plugin(&mut self, row: Option<(u64, String)>) -> Task<Message> {
        if self.plugins.grid_jump.is_some() { return Task::none(); }
        if self.plugins.busy { return Task::none(); }
        if let Some(reply) = &self.plugins.reply {
            let index = match &row {
                Some((generation, id)) if *generation == self.plugins.generation() => reply.items.iter().position(|item| &item.id == id),
                Some(_) => None,
                None => Some(self.plugins.selected),
            };
            if let Some(index) = index && let Some(item) = reply.items.get(index) {
                self.plugins.selected = index;
                if reply.list.as_ref().is_some_and(|list| list.details_on_activate.contains(&item.id)) {
                    self.palette_token = self.palette_token.wrapping_add(1);
                    let mut palette = Palette::plugin(self.palette_token, self.plugins.generation(), item)
                        .with_fields(reply.list.as_ref(), &item.id);
                    palette.show_details();
                    self.palette = Some(palette);
                    return Task::none();
                }
            }
        }
        self.plugins.invoke(row)
    }

    fn move_selection(&mut self, delta: i32) -> Task<Message> {
        if let Some(palette) = &mut self.palette { palette.move_selection(delta); }
        else if self.plugins.grid_view { return self.move_grid(false, delta); }
        else if self.plugins.active.is_some() {
            self.plugins.move_selection(delta);
            if !self.plugins.busy && let Some(target) = self.selected_reveal_offset() {
                return self.rich_scroll_to(target);
            }
        } else if delta < 0 { self.search.move_up(); }
        else { self.search.move_down(); }
        Task::none()
    }

    fn start_grid_recovery(&mut self, generation: u64) -> Task<Message> {
        self.plugins.start_grid_recovery(generation).map_or_else(Task::none, |(until, task)|
            Task::batch([task, grid_recovery_timer(until)]))
    }

    fn move_grid(&mut self, horizontal: bool, direction: i32) -> Task<Message> {
        let previous = self.plugins.selected;
        let Some(query) = self.plugins.move_grid_selection(horizontal, direction) else {
            return self.reset_grid_preview_after_selection(previous);
        };
        let Some(mut value) = self.plugins.active.clone() else { return Task::none(); };
        value.query = query;
        self.open_plugin(value)
    }

    fn reset_grid_preview_after_selection(&self, previous: usize) -> Task<Message> {
        if self.plugins.selected == previous { return Task::none(); }
        operation::scroll_to(Id::new(GRID_PREVIEW_SCROLL_ID), operation::AbsoluteOffset { x: None, y: Some(0.0) })
    }

    fn submit_grid_jump(&mut self, month: Option<u32>) -> Task<Message> {
        let Some(query) = self.plugins.grid_jump_query(month) else { return Task::none(); };
        let Some(mut value) = self.plugins.active.clone() else { return Task::none(); };
        value.query = query;
        self.open_plugin(value)
    }

    fn activate(&mut self) -> Task<Message> {
        if self.plugins.grid_jump.is_some() { return self.submit_grid_jump(None); }
        if let Some(palette) = &self.palette { return self.choose_action(palette.token, palette.selected); }
        if self.plugins.active.is_some() {
            if self.rich_viewport.restore_pending { return Task::none(); }
            // Mouse scrolling does not select a different meeting. Enter must
            // reveal a hidden selection before it is allowed to activate it.
            if !self.plugins.busy && let Some(target) = self.selected_reveal_offset() {
                return self.rich_scroll_to(target);
            }
            return self.activate_plugin(None);
        }
        let Some(entry) = self.search.selected() else { return Task::none() };
        self.launch_path(entry.path.clone())
    }

    fn launch_path(&mut self, path: PathBuf) -> Task<Message> {
        let WindowState::Visible(id) = self.window else { return Task::none() };
        if self.launching.is_some() { return Task::none(); }
        self.launching = Some(id);
        self.record_pending_launch = self.preferences.search.personalized_ranking;
        self.notice = None;
        let launched_path = path.clone();
        background("oml-launch", move || applications::launch(&path), move |result| Message::LaunchFinished(id, launched_path, result))
    }

    fn rich_list(&self) -> Option<&oml_plugin_sdk::presentation::ListPresentation> {
        self.plugins.reply.as_ref().and_then(|reply| {
            reply.list.as_ref().filter(|list| list.grid.is_none() && list.status.is_none() && !reply.items.is_empty())
        })
    }

    fn rich_scroll_to(&mut self, offset: f32) -> Task<Message> {
        self.rich_viewport.offset = offset;
        operation::scroll_to(Id::new(RICH_SCROLL_ID), operation::AbsoluteOffset { x: None, y: Some(offset) })
    }

    fn selected_reveal_offset(&self) -> Option<f32> {
        let list = self.rich_list()?;
        let height = self.rich_viewport.height?;
        let current = self.rich_viewport.offset;
        let target = window_layout::rich_reveal_offset(list, self.plugins.selected, current, height);
        ((target - current).abs() > 0.01).then_some(target)
    }

    fn restore_rich_scroll(&mut self) -> Task<Message> {
        if !self.rich_viewport.restore_pending || self.resize_pending || self.palette.is_some()
            || self.rich_list().is_none() || !matches!(self.window, WindowState::Visible(_)) {
            return Task::none();
        }
        self.rich_viewport.restore_pending = false;
        // A redraw can report the viewport before ResizeFinished is delivered.
        // Keep that measurement, but never let it overwrite the saved offset.
        let target = if self.rich_viewport.reveal_on_measure {
            self.selected_reveal_offset().unwrap_or(self.rich_viewport.offset)
        } else { self.rich_viewport.offset };
        self.rich_scroll_to(target)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if self.quitting {
            return if matches!(message, Message::PluginsStopped) { iced::exit() } else { Task::none() };
        }
        let had_list = self.rich_list().is_some();
        let had_replacing_palette = self.palette.is_some() && self.palette_overlay().is_none();
        let had_search = self.plugins.rich_view && !self.plugins.grid_view && !self.plugins.reply.as_ref().is_some_and(|reply|
            reply.list.as_ref().is_some_and(|list| list.status.is_some()));
        let accepted_reply = matches!(&message, Message::PluginResults(generation, Ok(_)) if *generation == self.plugins.generation());
        let task = self.update_inner(message);
        let has_list = self.rich_list().is_some();
        let mut focus = Task::none();
        if !has_list {
            self.rich_viewport = window_layout::RichViewport::default();
        } else if !had_list {
            self.rich_viewport = window_layout::RichViewport { reveal_on_measure: true, restore_pending: true, ..Default::default() };
        } else if had_replacing_palette && self.palette.is_none() {
            // Only full-page Details replaces the rich list now. Restore its
            // previous offset; overlay dismissal leaves the widget mounted.
            self.rich_viewport.restore_pending = true;
        }
        if accepted_reply && let Some(height) = self.rich_viewport.height
            && let Some(list) = self.rich_list()
            && let Some(reply) = &self.plugins.reply {
            let (_, content_height) = window_layout::rich_row_bounds(list, reply.items.len() - 1);
            let maximum = (content_height - height).max(0.0);
            if self.rich_viewport.offset > maximum {
                self.rich_viewport.offset = maximum;
                self.rich_viewport.restore_pending = true;
            }
        }
        if accepted_reply && !had_search && self.palette.is_none() && self.plugins.rich_view && !self.plugins.grid_view
            && self.plugins.reply.as_ref().is_some_and(|reply| reply.list.as_ref().is_some_and(|list| list.status.is_none()))
            && matches!(self.window, WindowState::Visible(_)) {
            focus = operation::focus(Id::new(SEARCH_ID));
        }
        let resize = self.resize_for_content();
        let restore = self.restore_rich_scroll();
        Task::batch([task, focus, self.load_visible_icons(), resize, restore])
    }

    fn resize_for_content(&mut self) -> Task<Message> {
        let WindowState::Visible(id) = self.window else { return Task::none(); };
        if !self.wants_window || self.resize_pending { return Task::none(); }
        let rich = self.plugins.active.is_some() && self.plugins.rich_view;
        // Grid and list presentations share one dedicated workspace. A change
        // of presentation within a command must not resize or recenter it.
        let width = if rich { window_layout::RICH_WIDTH } else { window_layout::WIDTH };
        let height = if let Some(palette) = self.palette.as_ref().filter(|_| self.palette_overlay().is_none()) {
            if palette.kind == PaletteKind::Details { window_layout::RICH_HEIGHT } else { window_layout::actions(palette.choices.len(), palette.preview.is_some()) }
        } else if rich {
            if self.plugins.busy { return Task::none(); }
            let status = self.plugins.reply.as_ref().and_then(|reply| reply.list.as_ref()).is_some_and(|list| list.status.is_some());
            window_layout::rich_height(status, self.plugins.navigation.is_some())
        } else if self.plugins.active.is_some() {
            // Keep the previous size until the latest query actually settles.
            if self.plugins.busy { return Task::none(); }
            window_layout::plugin(self.plugins.reply.as_ref().map_or(0, |reply| reply.items.len()))
        } else {
            window_layout::applications(self.search.result_count(), self.scanning || self.activation_scanning)
        };
        if height == self.requested_height && width == self.requested_width { return Task::none(); }
        let horizontal_offset = (self.requested_width - width) / 2.0;
        self.requested_height = height;
        self.requested_width = width;
        self.resize_pending = true;
        let size = Size::new(width, f32::from(height));
        // Serialize geometry changes, including anchoring. Wayland does not
        // expose top-level positions; leave placement to its compositor.
        window::position(id).then(move |position| {
            let resize = window::resize::<Message>(id, size);
            let task = if let Some(mut position) = position {
                position.x += horizontal_offset;
                resize.chain(window::move_to(id, position))
            } else { resize };
            task.chain(Task::done(Message::ResizeFinished(id)))
        })
    }

    fn load_visible_icons(&mut self) -> Task<Message> {
        if !matches!(self.window, WindowState::Visible(_)) || !self.wants_window || self.icons_pending || self.plugins.active.is_some() {
            return Task::none();
        }
        // Selected result first, then the current visible rows. Re-evaluate the
        // current query after every completion; never queue six stale requests.
        let mut missing = None;
        if let Some(app) = self.search.selected() && !self.icons.touch(&app.path) {
            missing = Some(app.path.clone());
        }
        for index in self.search.visible_range(VISIBLE_RESULTS) {
            if let Some(app) = self.search.result(index) && !self.icons.touch(&app.path) && missing.is_none() {
                missing = Some(app.path.clone());
            }
        }
        let Some(path) = missing else { return Task::none(); };
        self.icons_pending = true;
        let worker_path = path.clone();
        let started = Instant::now();
        background("oml-icons", move || Ok(icons::load(&worker_path)),
            move |result| Message::IconLoaded(path, started.elapsed(), result))
    }

    fn active_shortcut(&self) -> Option<&str> {
        #[cfg(target_os = "macos")]
        { self.hotkey.as_ref().and_then(oml_platform::Hotkey::shortcut) }
        #[cfg(not(target_os = "macos"))]
        { None }
    }

    fn sync_tray(&mut self, enabled: bool) -> Result<(), String> {
        if enabled && self.tray.is_none() {
            self.tray = Some(tray::create(self.active_shortcut()).map_err(|error| error.to_string())?);
            if self.metrics { println!("[metrics] native tray created"); }
        } else if !enabled && self.tray.take().is_some() && self.metrics {
            println!("[metrics] native tray removed");
        }
        Ok(())
    }

    fn reset_history(&mut self) -> bool {
        self.record_pending_launch = false;
        self.search.clear_usage();
        match self.history_store.reset() {
            Ok(()) => { println!("Usage history cleared."); true }
            Err(error) => { eprintln!("Session history cleared; could not reset saved history: {error}"); false }
        }
    }

    fn reload_preferences(&mut self) -> bool {
        let result = Preferences::load(&self.paths).map_err(|e| e.to_string()).and_then(|prefs| {
            let theme = LauncherTheme::from_preference(&prefs.appearance.theme)?;
            // Stage fallible native changes before committing any live state.
            let new_tray = if prefs.general.show_tray_icon && self.tray.is_none() {
                Some(tray::create(self.active_shortcut()).map_err(|error| error.to_string())?)
            } else { None };
            #[cfg(target_os = "macos")]
            {
                if self.hotkey_override && prefs.shortcuts != self.preferences.shortcuts {
                    return Err("restart without --hotkey/--no-hotkey before editing shortcuts".into());
                }
                if !self.hotkey_override {
                    for entry in &prefs.shortcuts.plugin_commands {
                        if self.preferences.shortcuts.command(&entry.plugin, &entry.command) != Some(entry.shortcut.as_str())
                            && !oml_plugin_config::shortcut_eligible(&self.paths, &entry.plugin, &entry.command) {
                            return Err("Plugin command is not eligible for a global shortcut".into());
                        }
                    }
                    if let Some(manager) = &mut self.hotkey {
                        manager.replace_all(&prefs.shortcuts.toggle_launcher, &plugin_shortcuts(&self.paths, &prefs)).map_err(|error| error.to_string())?;
                    } else if prefs.shortcuts != self.preferences.shortcuts {
                        return Err("native shortcut manager unavailable; restart launcher".into());
                    }
                }
            }
            if !prefs.general.show_tray_icon { self.tray = None; }
            if let Some(new_tray) = new_tray { self.tray = Some(new_tray); }
            #[cfg(target_os = "macos")]
            if let Some(tray) = &self.tray { tray.set_shortcut(self.active_shortcut()); }
            if !prefs.search.personalized_ranking { self.record_pending_launch = false; }
            self.search.set_personalized_ranking(prefs.search.personalized_ranking);
            self.theme = theme;
            self.preferences = prefs;
            Ok(())
        });
        if let Err(error) = &result { eprintln!("Configuration reload rejected: {error}"); }
        result.is_ok()
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::IconLoaded(path, elapsed, result) => {
                self.icons_pending = false;
                let pixels = match result {
                    Ok(pixels) => pixels,
                    Err(error) => {
                        eprintln!("Icon worker failed: {error}");
                        None
                    }
                };
                if self.metrics {
                    println!("[metrics] icon {}: {} · {:.2} ms", path.display(),
                        if pixels.is_some() { "loaded" } else { "unavailable" },
                        elapsed.as_secs_f64() * 1000.0);
                }
                self.icons.insert(path, pixels);
                #[cfg(feature = "dev-tools")]
                oml_platform::ipc::record_developer_metrics(|snapshot| {
                    snapshot.icon_cache_entries = self.icons.len();
                    snapshot.last_icon_ms = Some(elapsed.as_secs_f64() * 1000.0);
                });
                if self.metrics {
                    println!("[metrics] icon cache: {}/{} entries · {} loaded · {} unavailable",
                        self.icons.len(), crate::icons::CACHE_LIMIT,
                        self.icons.loaded_count(), self.icons.len() - self.icons.loaded_count());
                }
                Task::none()
            }
            Message::ApplicationsLoaded(result) => {
                self.scanning = false;
                let started = self.scan_started.take();
                match result {
                    Ok((catalogue, worker, finished)) => {
                        let delivered = Instant::now();
                        let delivery = delivered.saturating_duration_since(finished);
                        self.last_scan = Some(Instant::now());
                        let count = catalogue.applications.len();
                        if catalogue.warnings > 0 {
                            eprintln!("Application discovery: {} unreadable entries or directories", catalogue.warnings);
                        }
                        if self.metrics && let Some(started) = started {
                            println!("[metrics] application discovery: {:.2} ms total · {:.2} ms worker · {:.2} ms delivery · {count} apps",
                                delivered.saturating_duration_since(started).as_secs_f64() * 1000.0,
                                worker.as_secs_f64() * 1000.0, delivery.as_secs_f64() * 1000.0);
                        }
                        #[cfg(feature = "dev-tools")]
                        oml_platform::ipc::record_developer_metrics(|snapshot| {
                            snapshot.applications = count;
                            snapshot.discovery_ms = started.map(|value| delivered.saturating_duration_since(value).as_secs_f64() * 1000.0);
                            snapshot.discovery_worker_ms = Some(worker.as_secs_f64() * 1000.0);
                            snapshot.discovery_delivery_ms = Some(delivery.as_secs_f64() * 1000.0);
                        });
                        let index_started = (self.metrics || cfg!(feature = "dev-tools")).then(Instant::now);
                        self.search.replace_catalogue(catalogue.applications);
                        if let Some(started) = index_started {
                            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                            if self.metrics { println!("[metrics] catalogue indexing: {elapsed:.2} ms"); }
                            #[cfg(feature = "dev-tools")]
                            oml_platform::ipc::record_developer_metrics(|snapshot| snapshot.catalogue_index_ms = Some(elapsed));
                        }
                    }
                    Err(error) => {
                        eprintln!("Application discovery failed: {error}");
                        self.notice = Some(Notice::Error("Application discovery failed. Reopen to retry.".into()));
                    }
                }
                Task::none()
            }
            Message::LaunchFinished(id, path, result) => {
                self.launching = None;
                let record = std::mem::take(&mut self.record_pending_launch);
                if result.is_ok() && record && self.search.record_launch(&path) {
                    if let Err(error) = self.history_store.save(self.search.usage()) {
                        eprintln!("Could not persist usage history: {error}");
                    }
                    if self.metrics {
                        println!("[metrics] usage history: {} entries", self.search.usage().len());
                    }
                }
                match result {
                    Ok(()) if self.is_visible(id) => self.dismiss(),
                    Ok(()) => Task::none(),
                    Err(error) => {
                        eprintln!("Application launch failed: {error}");
                        if self.is_visible(id) {
                            self.notice = Some(Notice::Error("Could not launch application. See terminal output.".into()));
                        }
                        Task::none()
                    }
                }
            }
            Message::InitializeDesktop => {
                let started = (self.metrics || cfg!(feature = "dev-tools")).then(Instant::now);
                #[cfg(target_os = "macos")]
                if let Err(error) = tray::accessory_mode() {
                    eprintln!("Could not hide Dock icon: {error}");
                }
                if let Err(error) = self.sync_tray(self.preferences.general.show_tray_icon) {
                    eprintln!("Tray unavailable: {error}. Keyboard and CLI activation remain available.");
                }
                if let Some(started) = started {
                    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                    if self.metrics { println!("[metrics] desktop initialization: {elapsed:.2} ms"); }
                    #[cfg(feature = "dev-tools")]
                    oml_platform::ipc::record_developer_metrics(|snapshot| snapshot.desktop_init_ms = Some(elapsed));
                }
                Task::none()
            }
            Message::TrayAction(action) if self.tray.is_some() => match action {
                tray::Action::Launcher(command) => self.update_inner(Message::Command(command)),
                tray::Action::Manager(page) => {
                    let dismiss = self.dismiss();
                    let launch = background("oml-manager", move || manager::open(page).map_err(|error| error.to_string()), Message::ManagerFinished);
                    Task::batch([dismiss, launch])
                }
            },
            Message::ManagerFinished(result) => {
                if let Err(error) = result {
                    eprintln!("Manager: {error}");
                }
                Task::none()
            }
            Message::ReloadConfig(ack) => {
                let reloaded = self.reload_preferences();
                let _ = ack.send(reloaded);
                // Manager can change a plugin's approvals or settings while
                // a command owns a live process. Do not retain that snapshot.
                if reloaded && self.command_view.is_some() { self.dismiss() } else { Task::none() }
            }
            Message::Command(Command::Open) => {
                self.wants_window = true;
                if let WindowState::Visible(id) = self.window {
                    return Task::batch([window::gain_focus(id), operation::focus(Id::new(SEARCH_ID))]);
                }
                self.reconcile()
            }
            Message::Command(Command::Close) => self.dismiss(),
            Message::Command(Command::Toggle) => {
                if self.wants_window && self.command_view.is_some() {
                    self.command_view = None;
                    self.pending_activation = None;
                    self.palette = None;
                    self.plugins.clear();
                    self.search.reset();
                    self.scroll_pixels = 0.0;
                    self.notice = None;
                    if let WindowState::Visible(id) = self.window {
                        return Task::batch([window::gain_focus(id), operation::focus(Id::new(SEARCH_ID))]);
                    }
                    self.reconcile()
                } else if self.wants_window { self.dismiss() } else {
                    self.wants_window = true;
                    self.reconcile()
                }
            }
            Message::ResetHistory(ack) => {
                let _ = ack.send(self.reset_history());
                Task::none()
            }
            Message::Command(Command::ResetHistory) => {
                self.reset_history();
                Task::none()
            }
            Message::Command(Command::Quit) => self.quit(),
            Message::Command(Command::Start | Command::Status) => Task::none(),
            Message::IpcFailed(error) => {
                eprintln!("Desktop activation unavailable: {error}");
                self.quit()
            }
            Message::Command(command @ (Command::Dark | Command::Light)) => {
                let theme = if command == Command::Dark { LauncherTheme::dark() } else { LauncherTheme::light() };
                match theme {
                    Ok(theme) => self.theme = theme,
                    Err(error) => eprintln!("Cannot load theme: {error}"),
                }
                Task::none()
            }
            Message::Opened(id) if self.window == WindowState::Opening(id) => {
                self.window = WindowState::Visible(id);
                if let Some(started) = self.open_requested_at.take() {
                    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                    if self.metrics { println!("[metrics] window open task completed in {elapsed:.2} ms (not first paint)"); }
                    #[cfg(feature = "dev-tools")]
                    oml_platform::ipc::record_developer_metrics(|snapshot| {
                        if snapshot.first_open_ms.is_none() { snapshot.first_open_ms = Some(elapsed); }
                        snapshot.last_open_ms = Some(elapsed);
                        snapshot.window_opens = snapshot.window_opens.saturating_add(1);
                    });
                }
                if self.wants_window {
                    let activation = self.pending_activation.take().map_or_else(Task::none, |value| self.open_plugin(value));
                    let index = self.refresh_activation(id);
                    Task::batch([native_window_shape(id), window::gain_focus(id), operation::focus(Id::new(SEARCH_ID)), activation, index])
                } else {
                    self.reconcile()
                }
            }
            Message::ResizeFinished(id) if self.is_visible(id) => {
                self.resize_pending = false;
                native_window_shape(id)
            }
            Message::Focused(id) if self.is_visible(id) || self.window == WindowState::Opening(id) => {
                self.has_focus = true;
                if let Some(started) = self.focus_requested_at.take() {
                    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                    if self.metrics { println!("[metrics] window focus acquired in {elapsed:.2} ms"); }
                    #[cfg(feature = "dev-tools")]
                    oml_platform::ipc::record_developer_metrics(|snapshot| {
                        if snapshot.first_focus_ms.is_none() { snapshot.first_focus_ms = Some(elapsed); }
                        snapshot.last_focus_ms = Some(elapsed);
                        snapshot.window_focuses = snapshot.window_focuses.saturating_add(1);
                    });
                }
                if self.is_visible(id) && self.palette.is_none() {
                    operation::focus(Id::new(SEARCH_ID))
                } else {
                    Task::none()
                }
            }
            Message::Unfocused(id) if self.is_visible(id) && self.has_focus => {
                self.has_focus = false;
                // Keep the calendar mounted while its explicit OS authorization
                // dialog or settings recovery is in progress. Escape still closes it.
                if self.preferences.general.dismiss_on_focus_loss && !self.plugins.recovery_waiting() { self.dismiss() } else { Task::none() }
            }
            Message::Unfocused(id) if self.window == WindowState::Opening(id) => {
                self.has_focus = false;
                Task::none()
            }
            Message::Closed(id) => {
                match self.window {
                    WindowState::Closing(current) if id == current => {
                        self.window = WindowState::Hidden;
                    }
                    WindowState::Opening(current) | WindowState::Visible(current) if id == current => {
                        self.window = WindowState::Hidden;
                        self.wants_window = false;
                        self.command_view = None;
                        self.open_requested_at = None;
                        self.focus_requested_at = None;
                    }
                    _ => return Task::none(),
                }
                self.has_focus = false;
                self.palette = None;
                self.plugins.clear();
                self.activation_index = ActivationIndex::default();
                if !self.wants_window { self.pending_activation = None; }
                self.reconcile()
            }
            Message::Dismiss(id) if self.is_visible(id) || self.window == WindowState::Opening(id) => self.dismiss(),
            Message::QueryChanged(query) if matches!(self.window, WindowState::Visible(_)) && self.palette.is_none() && !self.plugins.grid_view => {
                #[cfg(feature = "dev-tools")]
                { self.query_started = Some(Instant::now()); }
                let start = (self.metrics || cfg!(feature = "dev-tools")).then(Instant::now);
                self.notice = None;
                self.scroll_pixels = 0.0;
                // A direct command owns its search field. Even empty text or
                // text resembling an application query stays in that command.
                if self.command_view.is_some() && let Some(mut value) = self.plugins.active.clone() {
                    value.query = self.plugins.scoped_query(query);
                    return self.plugins.set(value, Trigger::Explicit, &self.paths);
                }
                let mut activation = plugins::parse_query(&query).map(|value| (value, Trigger::Explicit))
                    .or_else(|| self.activation_index.route(&query));
                if let Some((value, Trigger::Explicit)) = &mut activation
                    && let Some(previous) = &self.plugins.active
                    && previous.plugin == value.plugin
                {
                    value.command.clone_from(&previous.command);
                    value.mode.clone_from(&previous.mode);
                    value.cwd.clone_from(&previous.cwd);
                    value.arguments.clone_from(&previous.arguments);
                }
                self.search.set_query(query);
                if let Some(start) = start {
                    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
                    if self.metrics { println!("[metrics] application filter: {elapsed:.3} ms · {} results", self.search.result_count()); }
                    #[cfg(feature = "dev-tools")]
                    oml_platform::ipc::record_developer_metrics(|snapshot| snapshot.last_filter_ms = Some(elapsed));
                }
                if let Some((value, trigger)) = activation {
                    if self.command_view.as_ref().is_some_and(|(plugin, _)| plugin != &value.plugin) { self.command_view = None; }
                    self.plugins.set(value, trigger, &self.paths)
                } else { self.command_view = None; self.plugins.clear(); Task::none() }
            }
            Message::ActivationLoaded(id, result) => {
                self.activation_scanning = false;
                if !self.is_visible(id) {
                    if let WindowState::Visible(current) = self.window { return self.refresh_activation(current); }
                    return Task::none();
                }
                match result {
                    Ok(index) => self.activation_index = index,
                    Err(error) => eprintln!("Plugin activation index unavailable: {error}"),
                }
                // Typing can begin before static inspection completes. Never
                // replace a launched app, action palette or explicit interaction.
                if self.wants_window && self.palette.is_none() && self.launching.is_none()
                    && self.plugins.active.is_none()
                    && let Some((value, trigger)) = self.activation_index.route(self.search.query())
                { return self.plugins.set(value, trigger, &self.paths); }
                Task::none()
            }
            #[cfg(target_os = "macos")]
            Message::PluginShortcut(plugin, command) => {
                // Recheck approval and the current manifest on every activation.
                if self.preferences.shortcuts.command(&plugin, &command).is_none() { return Task::none(); }
                if !oml_plugin_config::shortcut_eligible(&self.paths, &plugin, &command) {
                    let _ = self.reload_preferences();
                    return Task::none();
                }
                let target = (plugin.clone(), command.clone());
                if self.wants_window && self.command_view.as_ref() == Some(&target) { return self.dismiss(); }
                self.update_inner(Message::PluginOpen(PluginActivation { plugin, command: Some(command), mode: None, query: String::new(), cwd: None, arguments: Default::default() }))
            }
            Message::PluginOpen(value) => {
                self.command_view = value.command.as_ref().map(|command| (value.plugin.clone(), command.clone()));
                self.palette = None;
                self.wants_window = true;
                if let WindowState::Visible(id) = self.window {
                    let task = self.open_plugin(value);
                    Task::batch([task, window::gain_focus(id), operation::focus(Id::new(SEARCH_ID))])
                } else {
                    self.pending_activation = Some(value);
                    self.reconcile()
                }
            }
            Message::PluginResults(generation, result) => {
                #[cfg(feature = "dev-tools")]
                if generation == self.plugins.generation() && self.plugins.active.is_some() {
                    let elapsed = self.query_started.take().map(|started| started.elapsed().as_secs_f64() * 1000.0);
                    oml_platform::ipc::record_developer_metrics(|snapshot| {
                        if let Ok(reply) = &result {
                            let mut timing = reply.timing.clone();
                            timing.input_to_reply_ms = elapsed;
                            if snapshot.first_plugin_query.is_none() { snapshot.first_plugin_query = Some(timing.clone()); }
                            snapshot.last_plugin_query = Some(timing);
                            snapshot.plugin_queries = snapshot.plugin_queries.saturating_add(1);
                        } else { snapshot.plugin_failures = snapshot.plugin_failures.saturating_add(1); }
                    });
                }
                self.plugins.results(generation, result, &self.paths)
            },
            Message::OpenFilter(generation, id) if matches!(self.window, WindowState::Visible(_)) => self.open_filter(generation, &id),
            Message::FilterShortcut(id) if self.is_visible(id) => {
                if self.palette.as_ref().is_some_and(|palette| palette.kind == PaletteKind::Filter) {
                    self.palette = None;
                    return operation::focus(Id::new(SEARCH_ID));
                }
                let filter = self.plugins.reply.as_ref().and_then(|reply| reply.list.as_ref())
                    .and_then(|list| list.filters.first()).map(|filter| filter.id.clone());
                if let Some(filter) = filter { self.open_filter(self.plugins.generation(), &filter) } else { Task::none() }
            }
            Message::PluginInvokeRow(generation, id) if matches!(self.window, WindowState::Visible(_)) && self.palette.is_none() => self.activate_plugin(Some((generation, id))),
            Message::PluginInvoked(generation, result) => {
                // Navigation supplies its own next query; do not race it with a
                // redundant refresh of the just-consumed lease.
                let refresh = !matches!(&result, Ok(Outcome::ReplaceQuery(_) | Outcome::Navigate { .. }));
                let (current, task) = self.plugins.action_finished(generation, result.is_ok(), refresh, &self.paths);
                if !current || !matches!(self.window, WindowState::Visible(_)) { return task; }
                let effect = match result {
                    Ok(Outcome::CopyText(text)) => {
                        if self.plugins.dismiss_after_copy() {
                            // Request the clipboard write before closing the window.
                            iced::clipboard::write(text).chain(self.dismiss())
                        } else {
                            self.plugins.notice = Some(Notice::Info(if self.plugins.retained_list() { "Copy requested" } else { "Copy requested. Edit the query to search again." }.into()));
                            iced::clipboard::write(text)
                        }
                    }
                    Ok(Outcome::Done) => {
                        if !self.plugins.recovery_waiting() {
                            self.plugins.notice = Some(Notice::Info(if self.plugins.retained_list() { "Action completed" } else { "Action completed. Edit the query to search again." }.into()));
                        }
                        Task::none()
                    }
                    Ok(Outcome::ReplaceQuery(query)) => {
                        if let Some(mut value) = self.plugins.active.clone() {
                            value.query = query;
                            self.open_plugin(value)
                        } else { Task::none() }
                    }
                    Ok(Outcome::Navigate { mode, query }) => {
                        if let Some(mut value) = self.plugins.active.clone() {
                            // Navigate is a new mode, not a request to reopen the entry command.
                            value.command = None;
                            value.mode = Some(mode);
                            value.query = query;
                            self.open_plugin(value)
                        } else { Task::none() }
                    }
                    Ok(Outcome::OpenUrl(url)) => {
                        let generation = self.plugins.generation();
                        background("oml-open-url", move || applications::open_url(&url), move |result| Message::UrlOpened(generation, result))
                    },
                    Err(error) => { self.plugins.notice = Some(Notice::Error(error)); Task::none() }
                };
                Task::batch([task, effect])
            }
            Message::UrlOpened(generation, result) if generation == self.plugins.generation() && matches!(self.window, WindowState::Visible(_)) => {
                if result.is_ok() && self.command_view.is_some() && self.plugins.rich_view {
                    return self.dismiss();
                }
                self.plugins.notice = Some(result.map_or_else(Notice::Error, |()| Notice::Info("Opened URL".into())));
                Task::none()
            }
            Message::ToggleActions(id) if self.is_visible(id) => self.toggle_actions(),
            Message::Escape(id) | Message::PluginBack(id) if self.is_visible(id) || self.window == WindowState::Opening(id) => {
                if self.plugins.grid_jump.take().is_some() { return Task::none(); }
                if self.palette.take().is_some() { return operation::focus(Id::new(SEARCH_ID)); }
                if let Some(navigation) = &self.plugins.navigation && let Some(mut value) = self.plugins.active.clone() {
                    value.query = navigation.back_query.clone();
                    return self.open_plugin(value);
                }
                self.dismiss()
            }
            Message::ClosePalette(token) if self.palette.as_ref().is_some_and(|palette| palette.token == token)
                && matches!(self.window, WindowState::Visible(_)) => {
                self.palette = None;
                operation::focus(Id::new(SEARCH_ID))
            }
            Message::ChooseAction(token, index) if matches!(self.window, WindowState::Visible(_)) => self.choose_action(token, index),
            Message::MoveUp(id) if self.is_visible(id) => self.move_selection(-1),
            Message::MoveDown(id) if self.is_visible(id) => self.move_selection(1),
            Message::GridRecoveryInvoke(generation) if matches!(self.window, WindowState::Visible(_)) && self.palette.is_none() => self.start_grid_recovery(generation),
            Message::GridRecoveryRefresh(generation) if matches!(self.window, WindowState::Visible(_)) && self.palette.is_none() => self.plugins.refresh_grid_recovery(generation, &self.paths),
            Message::GridRecoveryKey(id, invoke) if self.is_visible(id) && self.palette.is_none() => {
                let generation = self.plugins.generation();
                if invoke { self.start_grid_recovery(generation) }
                else { self.plugins.refresh_grid_recovery(generation, &self.paths) }
            }
            Message::GridRecoveryTick(until, success) => {
                if !success || !matches!(self.window, WindowState::Visible(_)) {
                    self.plugins.stop_grid_recovery(until);
                    Task::none()
                } else if let Some(task) = self.plugins.tick_grid_recovery(until, &self.paths) {
                    Task::batch([task, grid_recovery_timer(until)])
                } else { Task::none() }
            }
            Message::GridJumpKey(id) if self.is_visible(id) && self.palette.is_none() => {
                if self.plugins.open_grid_jump() { operation::focus(Id::new(GRID_JUMP_ID)) } else { Task::none() }
            }
            Message::GridJumpOpen(generation) if matches!(self.window, WindowState::Visible(_))
                && generation == self.plugins.generation() && self.palette.is_none() => {
                if self.plugins.open_grid_jump() { operation::focus(Id::new(GRID_JUMP_ID)) } else { Task::none() }
            }
            Message::GridJumpInput(generation, text) if matches!(self.window, WindowState::Visible(_))
                && generation == self.plugins.generation() && self.plugins.date_jump().is_some() => {
                if let Some(draft) = &mut self.plugins.grid_jump {
                    *draft = text.chars().take(48).collect();
                }
                Task::none()
            }
            Message::GridJumpYear(generation, delta) if matches!(self.window, WindowState::Visible(_))
                && generation == self.plugins.generation() && matches!(delta, -1 | 1) => {
                if let (Some(current), Some(draft)) = (self.plugins.date_jump(), &mut self.plugins.grid_jump)
                    && let Some(year) = crate::grid_jump::picker_year(draft, current) {
                    let next = (year as i32 + delta).clamp(1, 9999);
                    *draft = format!("{next:04}");
                }
                operation::focus(Id::new(GRID_JUMP_ID))
            }
            Message::GridJumpMonth(generation, month) if matches!(self.window, WindowState::Visible(_))
                && generation == self.plugins.generation() => self.submit_grid_jump(Some(month)),
            Message::GridJumpSubmit(generation) if matches!(self.window, WindowState::Visible(_))
                && generation == self.plugins.generation() => self.submit_grid_jump(None),
            Message::GridJumpClose(generation) if matches!(self.window, WindowState::Visible(_))
                && generation == self.plugins.generation() => {
                self.plugins.grid_jump = None;
                Task::none()
            }
            Message::GridSelect(generation, id) if matches!(self.window, WindowState::Visible(_)) && self.palette.is_none() => {
                let previous = self.plugins.selected;
                self.plugins.select_grid_cell(generation, &id);
                self.reset_grid_preview_after_selection(previous)
            }
            Message::GridMove(id, direction) if self.is_visible(id) && self.palette.is_none() => {
                self.move_grid(true, direction)
            }
            Message::GridKey(id, kind) if self.is_visible(id) && self.palette.is_none() => {
                self.plugins.invoke_grid_control(self.plugins.generation(), kind)
            }
            Message::GridControl(generation, kind) if matches!(self.window, WindowState::Visible(_)) && self.palette.is_none() => {
                self.plugins.invoke_grid_control(generation, kind)
            }
            Message::RichScrolled(id, generation, offset, height) if self.is_visible(id)
                && generation == self.plugins.generation() && self.palette.is_none()
                && self.rich_list().is_some()
                && offset.is_finite() && offset >= 0.0 && height.is_finite() && height > 0.0 => {
                if self.resize_pending || self.rich_viewport.restore_pending {
                    if self.rich_viewport.reveal_on_measure { self.rich_viewport.height = Some(height); }
                    return Task::none();
                }
                self.rich_viewport.height = Some(height);
                self.rich_viewport.offset = offset;
                if std::mem::take(&mut self.rich_viewport.reveal_on_measure) {
                    // A larger final viewport may already fit the initial
                    // selection. Recompute from the top instead of centering.
                    let list = self.rich_list().expect("checked rich list");
                    let target = window_layout::rich_reveal_offset(list, self.plugins.selected, 0.0, height);
                    if (target - offset).abs() > 0.01 { return self.rich_scroll_to(target); }
                }
                Task::none()
            }
            // The global wheel listener already handles menu navigation. This
            // message only lets the overlay consume the widget event.
            Message::OverlayScrollCaptured => Task::none(),
            Message::Scroll(id, delta) if self.is_visible(id) => {
                // The native rich scrollable owns wheel/trackpad events. The
                // global listener also receives captured events, so never route
                // them through the legacy row-selection handler in this view.
                if self.palette.as_ref().is_some_and(|palette| palette.kind == PaletteKind::Details)
                    || (self.palette.is_none() && self.plugins.rich_view) { return Task::none(); }
                let rows = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => {
                        self.scroll_pixels = 0.0;
                        -y.round().clamp(-6.0, 6.0) as i32
                    }
                    mouse::ScrollDelta::Pixels { y, .. } => {
                        self.scroll_pixels += -y;
                        let row_pitch = if self.palette.is_some() { window_layout::ACTION_ROW_HEIGHT } else if self.plugins.active.is_some() { window_layout::PLUGIN_ROW_HEIGHT } else { window_layout::APP_ROW_HEIGHT };
                        let row_pitch = f32::from(row_pitch + window_layout::ROW_GAP);
                        let rows = (self.scroll_pixels / row_pitch).trunc().clamp(-6.0, 6.0) as i32;
                        if rows != 0 { self.scroll_pixels %= row_pitch; }
                        rows
                    }
                };
                if let Some(palette) = &mut self.palette { palette.move_selection(rows); } else if self.plugins.active.is_some() { self.plugins.move_selection(rows); } else { self.search.scroll_rows(rows); }
                Task::none()
            }
            Message::Activate(id) if self.is_visible(id) => self.activate(),
            Message::ActivateRow(path) if matches!(self.window, WindowState::Visible(_)) && self.plugins.active.is_none() && self.palette.is_none() => {
                // A refresh may reorder results between rendering and receiving the click.
                // Activate only the exact path associated with that row.
                if let Some(index) = (0..self.search.result_count()).find(|&i| self.search.result(i).is_some_and(|app| app.path == path)) {
                    self.search.select(index);
                    self.launch_path(path)
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }

    fn quit(&mut self) -> Task<Message> {
        self.quitting = true;
        let workers = self.plugins.stop();
        background("oml-plugin-stop", move || {
            // Tray Quit uses the same path. Do not block the Iced event loop.
            if let Err(error) = oml_platform::ipc::Endpoint::for_manager().and_then(|endpoint| endpoint.quit_if_running().and_then(|()| endpoint.wait_stopped(Duration::from_secs(30)))) {
                eprintln!("Manager shutdown: {error}");
            }
            for worker in workers { let _ = worker.join(); }
            Ok(())
        }, |_| Message::PluginsStopped)
    }

    fn open_plugin(&mut self, value: PluginActivation) -> Task<Message> {
        #[cfg(feature = "dev-tools")]
        { self.query_started = Some(Instant::now()); }
        self.palette = None;
        if self.command_view.is_some() { self.search.reset(); }
        else { self.search.set_query(plugins::display_query(&value)); }
        self.plugins.set(value, Trigger::Explicit, &self.paths)
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if self.command_view.is_some() && self.pending_activation.is_some() && self.window == WindowState::Opening(id) {
            return view::opening_command(&self.theme, id);
        }
        if let Some(palette) = self.palette.as_ref().filter(|_| self.palette_overlay().is_none()) { return view::actions(palette, &self.theme, id); }
        if let Some(active) = &self.plugins.active {
            let query = if self.command_view.is_some() { self.plugins.visible_query(&active.query) } else { self.search.query() };
            return view::plugin_search(query, &self.plugins, &self.theme, id, self.activation_index.name(&active.plugin), self.palette_overlay());
        }
        view::launcher(&self.search, &self.icons, &self.theme, self.scanning, self.launching.is_some(), self.notice.as_ref(), id)
    }

    fn theme(&self, _: window::Id) -> Theme { self.theme.iced() }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            window::close_events().map(Message::Closed),
            event::listen_with(window_event),
        ])
    }
}

fn window_event(event: Event, _: event::Status, id: window::Id) -> Option<Message> {
    // Deliberately receive captured key events too: the search field normally owns focus.
    // Enter is handled here only (no text_input.on_submit), so it cannot activate twice.
    match event {
        Event::Window(window::Event::CloseRequested) => Some(Message::Dismiss(id)),
        Event::Window(window::Event::Focused) => Some(Message::Focused(id)),
        Event::Window(window::Event::Unfocused) => Some(Message::Unfocused(id)),
        Event::Mouse(mouse::Event::WheelScrolled { delta }) => Some(Message::Scroll(id, delta)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowDown), modifiers, repeat: false, .. }) if modifiers.alt() && !modifiers.control() && !modifiers.shift() && !modifiers.logo() => Some(Message::FilterShortcut(id)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Enter), modifiers, repeat: false, .. }) if modifiers.alt() && !modifiers.control() && !modifiers.shift() && !modifiers.logo() => Some(Message::ToggleActions(id)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Character(key), modifiers, repeat: false, .. }) if modifiers.is_empty() && key.eq_ignore_ascii_case("g") => Some(Message::GridJumpKey(id)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Character(key), modifiers, repeat: false, .. }) if modifiers.is_empty() && key.eq_ignore_ascii_case("a") => Some(Message::GridRecoveryKey(id, true)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Character(key), modifiers, repeat: false, .. }) if modifiers.is_empty() && key.eq_ignore_ascii_case("r") => Some(Message::GridRecoveryKey(id, false)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Character(key), modifiers, repeat: false, .. }) if modifiers.is_empty() && key.eq_ignore_ascii_case("t") => Some(Message::GridKey(id, GridControlKind::Reset)),
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(key @ (Named::PageUp | Named::PageDown)), modifiers, repeat: false, .. }) if modifiers.is_empty() || (modifiers.shift() && !modifiers.alt() && !modifiers.control() && !modifiers.logo()) => {
            Some(Message::GridKey(id, match (key, modifiers.shift()) {
                (Named::PageUp, false) => GridControlKind::Previous,
                (Named::PageUp, true) => GridControlKind::PreviousLarge,
                (Named::PageDown, false) => GridControlKind::Next,
                _ => GridControlKind::NextLarge,
            }))
        }
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(key), modifiers, repeat, .. }) if modifiers.is_empty() => {
            match key {
                Named::ArrowLeft => Some(Message::GridMove(id, -1)),
                Named::ArrowRight => Some(Message::GridMove(id, 1)),
                Named::ArrowUp => Some(Message::MoveUp(id)),
                Named::ArrowDown => Some(Message::MoveDown(id)),
                Named::Enter if !repeat => Some(Message::Activate(id)),
                Named::Escape if !repeat => Some(Message::Escape(id)),
                _ => None,
            }
        }
        _ => None,
    }
}

// The native permission helper returns before the OS prompt completes.
// A single bounded timer chain exists only after an explicit recovery action.
fn grid_recovery_timer(until: Instant) -> Task<Message> {
    background("oml-grid-recovery", || {
        std::thread::sleep(Duration::from_secs(2));
        Ok(())
    }, move |result| Message::GridRecoveryTick(until, result.is_ok()))
}

// Blocking filesystem and desktop-launch work runs on short-lived worker threads.
fn background<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    message: impl FnOnce(Result<T, String>) -> Message + Send + 'static,
) -> Task<Message> {
    let (sender, receiver) = oneshot::channel();
    match std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = sender.send(work());
    }) {
        Ok(worker) => {
            drop(worker);
            Task::perform(async move {
                receiver.await.unwrap_or_else(|_| Err(String::from("Worker stopped unexpectedly")))
            }, message)
        }
        Err(error) => Task::done(message(Err(error.to_string()))),
    }
}

#[cfg(target_os = "macos")]
fn plugin_shortcuts(paths: &Paths, prefs: &Preferences) -> Vec<(String, oml_platform::HotkeyTarget)> {
    prefs.shortcuts.plugin_commands.iter().filter(|entry| oml_plugin_config::shortcut_eligible(paths, &entry.plugin, &entry.command))
        .map(|entry| (entry.shortcut.clone(), oml_platform::HotkeyTarget::Plugin { plugin: entry.plugin.clone(), command: entry.command.clone() })).collect()
}
