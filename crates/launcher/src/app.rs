use crate::theme::LauncherTheme;
use crate::view;
use iced::futures::channel::mpsc;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Id, operation};
use iced::{Element, Event, Size, Subscription, Task, Theme, event, window};
use oml_core::Search;
use oml_platform::Command;
use std::os::unix::net::UnixListener;
use std::time::Instant;

pub const SEARCH_ID: &str = "launcher-search";

#[derive(Debug, Clone)]
pub enum Message {
    Command(Command),
    Opened(window::Id),
    Closed(window::Id),
    Focused(window::Id),
    Unfocused(window::Id),
    IpcFailed(String),
    Dismiss(window::Id),
    QueryChanged(String),
    MoveUp(window::Id),
    MoveDown(window::Id),
    Activate(window::Id),
    ActivateRow(usize),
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
    theme: LauncherTheme,
    window: WindowState,
    wants_window: bool,
    metrics: bool,
    requested_at: Option<Instant>,
    has_focus: bool,
    #[cfg(target_os = "macos")]
    _hotkey: Option<oml_platform::Hotkey>,
}

pub fn run(
    theme: LauncherTheme,
    metrics: bool,
    visible: bool,
    listener: UnixListener,
    hotkey: Option<String>,
) -> iced::Result {
    iced::daemon(
        move || App::boot(theme.clone(), metrics, visible, &listener, hotkey.as_deref()),
        App::update,
        App::view,
    )
    .title(|_: &App, _: window::Id| String::from("One More Launcher"))
    .theme(App::theme)
    .subscription(App::subscription)
    .run()
}

impl App {
    fn boot(
        theme: LauncherTheme,
        metrics: bool,
        visible: bool,
        listener: &UnixListener,
        hotkey: Option<&str>,
    ) -> (Self, Task<Message>) {
        let (sender, receiver) = mpsc::channel(32);
        let ipc_sender = sender.clone();
        let worker = listener.try_clone().and_then(|listener| {
            std::thread::Builder::new().name("oml-ipc".into()).spawn(move || {
                let mut sender = ipc_sender;
                if let Err(error) = oml_platform::ipc::serve(listener, |command| {
                    sender.try_send(Message::Command(command)).is_ok()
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
            match oml_platform::Hotkey::register(shortcut, move |command| {
                match sender.lock() {
                    Ok(mut sender) => {
                        if sender.try_send(Message::Command(command)).is_err() {
                            eprintln!("Hotkey command queue unavailable");
                        }
                    }
                    Err(_) => eprintln!("Hotkey command queue unavailable"),
                }
            }) {
                Ok(manager) => {
                    println!("Global shortcut: {shortcut}");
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
            let _ = hotkey;
            drop(sender);
            println!("Bind one-more-launcher toggle to a shortcut in your desktop settings.");
        }
        let mut app = Self {
            search: Search::default(),
            theme,
            window: WindowState::Hidden,
            wants_window: visible,
            metrics,
            requested_at: None,
            has_focus: false,
            #[cfg(target_os = "macos")]
            _hotkey: hotkey,
        };
        let task = match worker {
            Ok(worker) => {
                // The worker blocks on the local socket for the process lifetime.
                drop(worker);
                Task::batch([Task::run(receiver, std::convert::identity), app.reconcile()])
            }
            Err(error) => Task::done(Message::IpcFailed(error.to_string())),
        };
        (app, task)
    }

    fn reconcile(&mut self) -> Task<Message> {
        match (self.window, self.wants_window) {
            (WindowState::Hidden, true) => {
                self.search.reset();
                self.has_focus = false;
                self.requested_at = self.metrics.then(Instant::now);
                let (id, task) = window::open(window::Settings {
                    size: Size::new(620.0, 400.0),
                    position: window::Position::Centered,
                    decorations: false,
                    resizable: false,
                    level: window::Level::AlwaysOnTop,
                    exit_on_close_request: false,
                    ..window::Settings::default()
                });
                self.window = WindowState::Opening(id);
                task.map(Message::Opened)
            }
            (WindowState::Visible(id), false) => {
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
        self.wants_window = false;
        self.reconcile()
    }

    fn activate(&mut self) -> Task<Message> {
        if let Some(entry) = self.search.selected() {
            println!("Preview selection: {} (no action executed)", entry.name);
            self.dismiss()
        } else {
            Task::none()
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Command(Command::Open) => {
                self.wants_window = true;
                if let WindowState::Visible(id) = self.window {
                    return Task::batch([window::gain_focus(id), operation::focus(Id::new(SEARCH_ID))]);
                }
                self.reconcile()
            }
            Message::Command(Command::Close) => self.dismiss(),
            Message::Command(Command::Toggle) => {
                self.wants_window = !self.wants_window;
                self.reconcile()
            }
            Message::Command(Command::Quit) => iced::exit(),
            Message::Command(Command::Start | Command::Status) => Task::none(),
            Message::IpcFailed(error) => {
                eprintln!("Desktop activation unavailable: {error}");
                iced::exit()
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
                if let Some(started) = self.requested_at.take() {
                    println!("[metrics] window open task completed in {:.2} ms (not first paint)", started.elapsed().as_secs_f64() * 1000.0);
                }
                if self.wants_window {
                    Task::batch([window::gain_focus(id), operation::focus(Id::new(SEARCH_ID))])
                } else {
                    self.reconcile()
                }
            }
            Message::Focused(id) if self.is_visible(id) || self.window == WindowState::Opening(id) => {
                self.has_focus = true;
                if self.is_visible(id) {
                    operation::focus(Id::new(SEARCH_ID))
                } else {
                    Task::none()
                }
            }
            Message::Unfocused(id) if self.is_visible(id) && self.has_focus => {
                self.has_focus = false;
                self.dismiss()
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
                        self.requested_at = None;
                    }
                    _ => return Task::none(),
                }
                self.has_focus = false;
                self.reconcile()
            }
            Message::Dismiss(id) if self.is_visible(id) || self.window == WindowState::Opening(id) => self.dismiss(),
            Message::QueryChanged(query) if matches!(self.window, WindowState::Visible(_)) => {
                let start = self.metrics.then(Instant::now);
                self.search.set_query(query);
                if let Some(start) = start {
                    println!("[metrics] fixture filter: {:.3} ms · {} results", start.elapsed().as_secs_f64() * 1000.0, self.search.results().len());
                }
                Task::none()
            }
            Message::MoveUp(id) if self.is_visible(id) => {
                self.search.move_up();
                Task::none()
            }
            Message::MoveDown(id) if self.is_visible(id) => {
                self.search.move_down();
                Task::none()
            }
            Message::Activate(id) if self.is_visible(id) => self.activate(),
            Message::ActivateRow(index) if matches!(self.window, WindowState::Visible(_)) && index < self.search.results().len() => {
                self.search.select(index);
                self.activate()
            }
            _ => Task::none(),
        }
    }

    fn view(&self, _: window::Id) -> Element<'_, Message> {
        view::launcher(&self.search, &self.theme)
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
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(key), modifiers, repeat, .. }) if modifiers.is_empty() => {
            match key {
                Named::ArrowUp => Some(Message::MoveUp(id)),
                Named::ArrowDown => Some(Message::MoveDown(id)),
                Named::Enter if !repeat => Some(Message::Activate(id)),
                Named::Escape if !repeat => Some(Message::Dismiss(id)),
                _ => None,
            }
        }
        _ => None,
    }
}
