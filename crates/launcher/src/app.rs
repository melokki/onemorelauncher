use crate::theme::LauncherTheme;
use crate::view;
use iced::futures::{Stream, channel::mpsc};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Id, operation};
use iced::{Element, Event, Size, Subscription, Task, Theme, event, window};
use oml_core::Search;
use oml_platform::Command;
use std::io::{self, BufRead};
use std::time::Instant;

pub const SEARCH_ID: &str = "launcher-search";

#[derive(Debug, Clone)]
pub enum Message {
    Command(Command),
    Opened(window::Id),
    Closed(window::Id),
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
}

pub fn run(theme: LauncherTheme, metrics: bool) -> iced::Result {
    iced::daemon(move || App::boot(theme.clone(), metrics), App::update, App::view)
        .title(|_: &App, _: window::Id| String::from("One More Launcher"))
        .theme(App::theme)
        .subscription(App::subscription)
        .run()
}

impl App {
    fn boot(theme: LauncherTheme, metrics: bool) -> (Self, Task<Message>) {
        let mut app = Self {
            search: Search::default(),
            theme,
            window: WindowState::Hidden,
            wants_window: true,
            metrics,
            requested_at: None,
        };
        let task = app.reconcile();
        (app, task)
    }

    fn reconcile(&mut self) -> Task<Message> {
        match (self.window, self.wants_window) {
            (WindowState::Hidden, true) => {
                self.search.reset();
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
            Message::Command(Command::Help) => {
                println!("{}", Command::HELP);
                Task::none()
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
                println!("Window closed. Type open to reopen or quit to exit.");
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
            Subscription::run(console),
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

fn console() -> impl Stream<Item = Message> {
    let (sender, receiver) = mpsc::unbounded();
    // Development-only blocking stdin reader. No timer or polling; removed when IPC arrives.
    drop(std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break; };
            if let Some(command) = Command::parse(&line) {
                if sender.unbounded_send(Message::Command(command)).is_err() || command == Command::Quit {
                    return;
                }
            } else if !line.trim().is_empty() {
                eprintln!("{}", Command::HELP);
            }
        }
        // A closed development console must not leave an unreachable daemon behind.
        let _ = sender.unbounded_send(Message::Command(Command::Quit));
    }));
    receiver
}
