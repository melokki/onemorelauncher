mod app;
mod theme;
mod view;

use std::path::PathBuf;
use theme::LauncherTheme;

const USAGE: &str = "One More Launcher — foundation prototype\n\nUsage: one-more-launcher [--theme dark|light|PATH] [--metrics]\n\nUse the terminal commands to reopen or quit after dismissing the window.";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut chosen = None;
    let mut metrics = false;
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
                chosen = Some(args.next().ok_or("--theme requires dark, light or a path")?);
            }
            Some("--metrics") => metrics = true,
            _ => return Err(format!("unknown argument: {arg:?}\n{USAGE}").into()),
        }
    }

    let theme = match chosen.as_deref() {
        None => LauncherTheme::dark()?,
        Some(value) if value == "dark" => LauncherTheme::dark()?,
        Some(value) if value == "light" => LauncherTheme::light()?,
        Some(value) => LauncherTheme::load(&PathBuf::from(value))?,
    };

    println!("One More Launcher {} · {} · tiny-skia", env!("CARGO_PKG_VERSION"), theme.name);
    println!("{}", oml_platform::Command::HELP);
    println!("This is a prototype. Results are fixtures; no applications are launched.");
    app::run(theme, metrics)?;
    Ok(())
}
