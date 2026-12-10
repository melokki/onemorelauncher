//! Explicit developer probe. Never starts plugins during discovery or startup.
use oml_plugin_runtime::{Approval, Cancellation, Package, Session, discover};
use oml_plugin_sdk::protocol::Query;
use std::{path::Path, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command, root] if command == "list" => {
            for (id, result) in discover(Path::new(root))? {
                match result {
                    Ok(package) => println!("{id} · {}", package.manifest().version),
                    Err(error) => println!("{id} · invalid: {error}"),
                }
            }
        }
        [command, root, id, text] if command == "run-trusted" => {
            let package = Package::load(Path::new(root), id)?;
            let cancellation = Cancellation::default();
            // Explicit opt-in; no host-mediated effects or context are granted.
            let mut session = Session::start(&package, Approval { enabled: true, capabilities: vec![] }, Duration::from_secs(2), &cancellation)?;
            let result = session.query(Query { text: text.clone(), mode: None, limit: 6, context: None, settings: Default::default(), filters: Default::default() }, &cancellation)?;
            for item in result.items { println!("{:?}", item.title); }
            session.shutdown()?;
        }
        _ => return Err("usage: probe list ROOT | probe run-trusted ROOT ID QUERY (executes trusted local code)".into()),
    }
    Ok(())
}
