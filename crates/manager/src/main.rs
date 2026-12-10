#[cfg(feature = "dev-tools")]
mod developer;
#[cfg(feature = "dev-tools")]
mod gallery;
mod app;
mod components;
mod preferences;
mod plugin_settings;
mod plugin_icon;
mod local_plugins;
mod marketplace;
mod startup;
mod view;

use oml_ipc::{Command, ipc::{Endpoint, Instance}};
use app::Page;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (page, start_launcher) = match args.next().as_deref() {
        None => (Page::General, true),
        Some("settings") => (Page::General, false),
        Some("marketplace" | "extensions") => (Page::Discover, false),
        Some("about") => (Page::About, false),
        Some("quit") => {
            if args.next().is_some() { return Err("quit accepts no arguments".into()); }
            // Manager-only shutdown. Do not send Quit to the launcher endpoint.
            let endpoint = Endpoint::for_manager()?;
            endpoint.quit_if_running()?;
            endpoint.wait_stopped(std::time::Duration::from_secs(30))?;
            return Ok(());
        }
        Some("--check-stopped") => {
            if args.next().is_some() { return Err("--check-stopped accepts no arguments".into()); }
            for endpoint in [Endpoint::for_user()?, Endpoint::for_manager()?] {
                if !matches!(endpoint.acquire(false)?, Instance::Absent) {
                    return Err("Close Manager and quit the launcher before installing".into());
                }
            }
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("Usage: one-more-launcher-manager [settings|marketplace|about|quit|--check-stopped]");
            return Ok(());
        }
        Some(value) => return Err(format!("unknown argument: {value}").into()),
    };
    if args.next().is_some() {
        return Err("expected at most one page argument".into());
    }
    let endpoint = Endpoint::for_manager()?;
    match endpoint.acquire(true)? {
        Instance::Existing => endpoint.send(match page {
            Page::Discover => Command::ShowMarketplace,
            Page::About => Command::ShowAbout,
            _ => Command::ShowSettings,
        })?,
        Instance::Primary(primary) => {
            let listener = primary.listener()?;
            app::run(page, listener, start_launcher)?;
            drop(primary);
        }
        Instance::Absent => return Err("could not acquire Manager instance".into()),
    }
    Ok(())
}
