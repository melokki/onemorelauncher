mod app;
mod history;
mod icons;
mod theme;
mod view;

use oml_platform::{Command, ipc::{Endpoint, Instance}};
use std::path::PathBuf;
use theme::LauncherTheme;

const USAGE: &str = "One More Launcher — application launcher\n\nUsage: one-more-launcher [open|toggle|start|close|quit|status|dark|light|reset-history] [OPTIONS]\n\n  open      Open or focus the launcher (default)\n  toggle    Toggle the window; start if not running\n  start     Start hidden; do nothing if already running\n  close     Dismiss the window without exiting\n  quit      Stop the daemon\n  status    Check whether the IPC endpoint responds\n  dark/light  Switch the running daemon's theme\n  reset-history  Clear local application usage history in the running daemon\n\nStartup options (open, toggle, start only):\n  --theme dark|light|PATH\n  --metrics\n  --hotkey SHORTCUT   macOS only; default ctrl+shift+space\n  --no-hotkey        Disable native macOS shortcut\n";

#[derive(Debug)]
struct Options {
    command: Command,
    theme: Option<PathBuf>,
    metrics: bool,
    hotkey: Option<String>,
    startup_options: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            command: Command::Open,
            theme: None,
            metrics: false,
            hotkey: Some(String::from("ctrl+shift+space")),
            startup_options: false,
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut options = Options::default();
    let mut has_command = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("One More Launcher {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--theme") => {
                options.theme = Some(PathBuf::from(args.next().ok_or("--theme requires dark, light or a path")?));
                options.startup_options = true;
            }
            Some("--metrics") => {
                options.metrics = true;
                options.startup_options = true;
            }
            Some("--hotkey") => {
                if !cfg!(target_os = "macos") {
                    return Err("--hotkey is macOS only; bind the toggle command in your Linux desktop settings".into());
                }
                options.hotkey = Some(args.next().ok_or("--hotkey requires a shortcut")?.into_string().map_err(|_| "shortcut must be UTF-8")?);
                options.startup_options = true;
            }
            Some("--no-hotkey") => {
                options.hotkey = None;
                options.startup_options = true;
            }
            Some(value) if !has_command && Command::parse(value).is_some() => {
                options.command = Command::parse(value).expect("command checked above");
                has_command = true;
            }
            _ => return Err(format!("unknown argument: {arg:?}\n{USAGE}").into()),
        }
    }
    if options.startup_options && !options.command.can_start() {
        return Err("startup options require open, toggle or start".into());
    }

    let endpoint = Endpoint::for_user()?;
    match endpoint.acquire(options.command.can_start())? {
        Instance::Existing => {
            if options.startup_options {
                return Err("launcher already running; quit it before changing startup options".into());
            }
            endpoint.send(options.command)?;
            if options.command == Command::Status {
                println!("One More Launcher is running (IPC responsive).");
            } else if options.command == Command::ResetHistory {
                println!("History reset requested. Check daemon output for persistence status.");
            }
            Ok(())
        }
        Instance::Absent => Err("One More Launcher is not running".into()),
        Instance::Primary(primary) => {
            let theme = match options.theme.as_deref() {
                None => LauncherTheme::dark()?,
                Some(value) if value == std::path::Path::new("dark") => LauncherTheme::dark()?,
                Some(value) if value == std::path::Path::new("light") => LauncherTheme::light()?,
                Some(value) => LauncherTheme::load(value)?,
            };
            println!("One More Launcher {} · {} · tiny-skia · PID {}", env!("CARGO_PKG_VERSION"), theme.name, std::process::id());
            println!("Discovering installed applications. Use a second invocation to control the daemon.");
            let result = app::run(theme, options.metrics, options.command != Command::Start, primary.listener()?, options.hotkey);
            // Hold the lock throughout the GUI lifetime; unlink only our socket.
            drop(primary);
            result?;
            Ok(())
        }
    }
}
