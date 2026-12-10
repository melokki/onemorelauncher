mod app;
mod preferences;
mod startup;
mod view;

use oml_ipc::{Command, ipc::{Endpoint, Instance}};
use app::Page;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let page = match args.next().as_deref() {
        None | Some("settings") => Page::General,
        Some("marketplace") => Page::Discover,
        Some("--help" | "-h") => {
            println!("Usage: one-more-launcher-manager [settings|marketplace]");
            return Ok(());
        }
        Some(value) => return Err(format!("unknown argument: {value}").into()),
    };
    if args.next().is_some() {
        return Err("expected at most one page argument".into());
    }
    let endpoint = Endpoint::for_manager()?;
    match endpoint.acquire(true)? {
        Instance::Existing => endpoint.send(if page == Page::Discover {
            Command::ShowMarketplace
        } else {
            Command::ShowSettings
        })?,
        Instance::Primary(primary) => {
            let listener = primary.listener()?;
            app::run(page, listener)?;
            drop(primary);
        }
        Instance::Absent => return Err("could not acquire Manager instance".into()),
    }
    Ok(())
}
