mod activation;
mod actions;
mod app;
mod history;
mod grid_jump;
mod icons;
mod semantic_icons;
mod plugins;
mod theme;
mod view;
mod window_layout;

use oml_config::{Paths, Preferences};
use oml_platform::{Command, ipc::{Endpoint, Instance}};
use std::path::PathBuf;
use theme::LauncherTheme;

const USAGE: &str = "One More Launcher — application launcher\n\nUsage: oml [open|toggle|start|close|quit|status|dark|light|reset-history|reload-config|settings|marketplace] [OPTIONS]\n\n  open      Open or focus the launcher (default)\n  open --plugin ID [--command COMMAND | --mode MODE] [--query TEXT] [--cwd PATH] [--arg KEY=VALUE]\n  toggle    Toggle the window; start if not running\n  start     Start hidden; do nothing if already running\n  close     Dismiss the window without exiting\n  quit      Stop the launcher and Manager\n  status    Check whether the IPC endpoint responds\n  dark/light  Switch the running daemon's theme\n  reset-history  Clear local application usage history in the running daemon\n  reload-config  Validate and apply saved live preferences\n  settings / extensions / about  Open the companion Manager when installed (marketplace is an alias)\n  migrate-theme PATH  Convert a legacy TOML theme to a new RON file\n\nStartup options (open, toggle, start only):\n  --theme dark|light|PATH\n  --metrics\n  --hotkey SHORTCUT   macOS only; default from config.ron (ctrl+shift+space)\n  --no-hotkey        Disable native macOS shortcut\n";

#[derive(Debug)]
struct Options {
    command: Command,
    theme: Option<PathBuf>,
    metrics: bool,
    hotkey: Option<String>,
    hotkey_override: bool,
    startup_options: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            command: Command::Open,
            theme: None,
            metrics: false,
            hotkey: None,
            hotkey_override: false,
            startup_options: false,
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(feature = "dev-tools")]
    if raw.first().is_some_and(|arg| arg == "--dev-benchmark") {
        if raw.len() != 1 { return Err("--dev-benchmark accepts no arguments".into()); }
        println!("{}", oml_core::benchmark::run());
        return Ok(());
    }
    if raw.first().is_some_and(|arg| arg == "open") && raw.get(1).is_some_and(|arg| arg == "--plugin") {
        return contextual_open(&raw[2..]);
    }
    let mut args = raw.into_iter().peekable();
    if let Some(page) = args.peek().and_then(|arg| arg.to_str()).and_then(oml_platform::manager::Page::parse) {
        let _ = args.next();
        if args.next().is_some() { return Err("Manager commands accept no additional arguments".into()); }
        oml_platform::manager::open_detached(page)?;
        return Ok(());
    }
    if args.peek().is_some_and(|arg| arg == "migrate-theme") {
        let _ = args.next();
        let path = PathBuf::from(args.next().ok_or("migrate-theme requires a TOML path")?);
        if args.next().is_some() { return Err("migrate-theme accepts exactly one path".into()); }
        let destination = oml_config::theme::ThemeFile::migrate_toml(&path)?;
        println!("Created {} (original retained)", destination.display());
        return Ok(());
    }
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
                options.hotkey_override = true;
                options.hotkey = Some(args.next().ok_or("--hotkey requires a shortcut")?.into_string().map_err(|_| "shortcut must be UTF-8")?);
                options.startup_options = true;
            }
            Some("--no-hotkey") => {
                options.hotkey = None;
                options.hotkey_override = true;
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
    if options.command == Command::Quit {
        let manager = Endpoint::for_manager()?;
        // Request both even if one of them rejects the command.
        // Stop Manager first so an in-flight startup cannot restart the daemon.
        let manager_result = manager.quit_if_running().and_then(|()| manager.wait_stopped(std::time::Duration::from_secs(30)));
        let launcher_result = endpoint.quit_if_running().and_then(|()| endpoint.wait_stopped(std::time::Duration::from_secs(30)));
        manager_result?;
        launcher_result?;
        return Ok(());
    }
    match endpoint.acquire(options.command.can_start())? {
        Instance::Existing => {
            if options.startup_options {
                return Err("launcher already running; quit it before changing startup options".into());
            }
            endpoint.send(options.command)?;
            if options.command == Command::Status {
                println!("One More Launcher is running (IPC responsive).");
            } else if options.command == Command::ResetHistory {
                println!("Usage history cleared.");
            }
            if options.command == Command::ReloadConfig { println!("Live preferences reloaded (theme, focus-loss behaviour, personalized ranking, tray visibility and macOS shortcut)."); }
            Ok(())
        }
        Instance::Absent => Err("One More Launcher is not running".into()),
        Instance::Primary(primary) => {
            let paths = Paths::for_user()?;
            let prefs = Preferences::initialize(&paths)?;
            let theme = match options.theme.as_deref() {
                None => LauncherTheme::from_preference(&prefs.appearance.theme)?,
                Some(value) if value == std::path::Path::new("dark") => LauncherTheme::dark()?,
                Some(value) if value == std::path::Path::new("light") => LauncherTheme::light()?,
                Some(value) => LauncherTheme::load(value)?,
            };
            println!("One More Launcher {} · {} · tiny-skia · PID {}", env!("CARGO_PKG_VERSION"), theme.name, std::process::id());
            println!("Discovering installed applications. Use a second invocation to control the daemon.");
            let hotkey = if options.hotkey_override { options.hotkey } else { Some(prefs.shortcuts.toggle_launcher.clone()) };
            let result = app::run(theme, options.metrics, options.command != Command::Start, primary.listener()?, (hotkey, options.hotkey_override), paths, prefs);
            // Hold the lock throughout the GUI lifetime; unlink only our socket.
            drop(primary);
            result?;
            Ok(())
        }
    }
}

fn contextual_open(args: &[std::ffi::OsString]) -> Result<(), Box<dyn std::error::Error>> {
    use std::{os::unix::process::CommandExt, process::Stdio};
    let activation = parse_contextual_open(args)?;
    let endpoint = Endpoint::for_user()?;
    if matches!(endpoint.acquire(false)?, Instance::Absent) {
        // The short-lived CLI exits after acknowledgement; the OS adopts the child.
        let _child = std::process::Command::new(std::env::current_exe()?).arg("start").process_group(0)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    }
    endpoint.activate_plugin(&activation)?;
    Ok(())
}

fn parse_contextual_open(args: &[std::ffi::OsString]) -> Result<oml_platform::ipc::PluginActivation, Box<dyn std::error::Error>> {
    use oml_platform::ipc::PluginActivation;
    let mut args = args.iter();
    let plugin = args.next().and_then(|arg| arg.to_str()).ok_or("--plugin requires a UTF-8 plugin ID")?;
    let mut activation = PluginActivation { plugin: plugin.into(), command: None, mode: None, query: String::new(), cwd: None, arguments: Default::default() };
    let mut has_query = false;
    while let Some(flag) = args.next() {
        let value = args.next().and_then(|arg| arg.to_str()).ok_or("context option requires a UTF-8 value")?;
        match flag.to_str() {
            Some("--command") if activation.command.is_none() => activation.command = Some(value.into()),
            Some("--mode") if activation.mode.is_none() => activation.mode = Some(value.into()),
            Some("--cwd") if activation.cwd.is_none() => activation.cwd = Some(value.into()),
            Some("--query") if !has_query => { activation.query = value.into(); has_query = true; }
            Some("--arg") => {
                let (key, value) = value.split_once('=').ok_or("--arg requires KEY=VALUE")?;
                if activation.arguments.insert(key.into(), value.into()).is_some() { return Err("duplicate argument key".into()); }
            }
            _ => return Err("unknown or duplicate context option".into()),
        }
    }
    plugins::validate_activation(&activation)?;
    Ok(activation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<oml_platform::ipc::PluginActivation, Box<dyn std::error::Error>> {
        parse_contextual_open(&args.iter().map(|arg| std::ffi::OsString::from(*arg)).collect::<Vec<_>>())
    }

    #[test]
    fn command_activation_accepts_empty_query_and_preserves_legacy_mode() {
        let command = parse(&["org.example.agenda", "--command", "schedule"]).unwrap();
        assert_eq!(command.command.as_deref(), Some("schedule"));
        assert_eq!(command.query, "");
        assert!(command.mode.is_none());
        let legacy = parse(&["org.example.fixture", "--mode", "workspaces", "--query", "hello"]).unwrap();
        assert!(legacy.command.is_none());
        assert_eq!(legacy.mode.as_deref(), Some("workspaces"));
        assert_eq!(legacy.query, "hello");
    }

    #[test]
    fn terminal_activation_preserves_literal_context_arguments() {
        use oml_plugin_sdk::{protocol::InvocationContext, terminal::TmuxTarget};
        let activation = parse(&["org.onemorelauncher.terminal", "--command", "search-tabs",
            "--cwd", "/tmp/My Project", "--arg", "terminal.backend=tmux",
            "--arg", "terminal.socket=/tmp/tmux-1000/default", "--arg", "terminal.server-pid=1234",
            "--arg", "terminal.session=$1", "--arg", "terminal.window=@2", "--arg", "terminal.pane=%3",
            "--arg", "terminal.client=/dev/pts/2"]).unwrap();
        let context = InvocationContext { cwd: activation.cwd, arguments: activation.arguments };
        let target = TmuxTarget::from_invocation(Some(&context)).unwrap().unwrap();
        assert_eq!(target.cwd, "/tmp/My Project");
        assert_eq!(target.pane, "%3");
        assert_eq!(target.session, "$1");
        assert_eq!(target.client.as_deref(), Some("/dev/pts/2"));
        assert!(parse(&["org.example.fixture", "--arg", "terminal.pane=%1", "--arg", "terminal.pane=%2"]).is_err());
    }

    #[test]
    fn command_and_mode_cannot_be_combined_or_repeated() {
        assert!(parse(&["org.example.agenda", "--command", "schedule", "--mode", "other"]).is_err());
        assert!(parse(&["org.example.agenda", "--command", "schedule", "--command", "today"]).is_err());
        assert!(parse(&["org.example.agenda", "--command", "../bad"]).is_err());
        assert!(parse(&["org.example.agenda", "--command"]).is_err());
    }
}
