//! Test-only native peer. Never installed or linked into either desktop binary.
use oml_plugin_sdk::{
    PROTOCOL_VERSION,
    framing::{read_frame, write_frame},
    presentation::{Group, ListPresentation},
    protocol::{Action, Outcome, Request, RequestMessage, Response, ResponseMessage, SearchResult},
};
use std::{io::{self, Write}, time::Duration};

fn main() -> io::Result<()> {
    let directory = std::env::current_dir()?;
    let id = directory.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Some(request) = read_frame::<Request>(&mut input)? {
        let message = match request.message {
            RequestMessage::Hello { .. } => ResponseMessage::Ready {
                protocol: PROTOCOL_VERSION,
                plugin_id: if id.ends_with("wrong") { "org.example.other" } else { id }.into(),
            },
            RequestMessage::Query(query) => {
                if id.ends_with("crash") { std::process::exit(2); }
                if id.ends_with("timeout") { std::thread::sleep(Duration::from_secs(10)); }
                if id.ends_with("trickle") {
                    loop {
                        output.write_all(b" ")?;
                        output.flush()?;
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                if id.ends_with("oversized") {
                    output.write_all(&vec![b'x'; oml_plugin_sdk::framing::MAX_FRAME_BYTES + 1])?;
                    output.flush()?;
                    continue;
                }
                if id.ends_with("malformed") { output.write_all(b"not-json\n")?; output.flush()?; continue; }
                let items = vec![SearchResult {
                    id: "answer".into(), title: if query.text.is_empty() && query.mode.as_deref() == Some("schedule") { "Fixture schedule".into() } else { query.text }, subtitle: query.settings.get("precision").map(|value| format!("{value:?}")), preview: None,
                    actions: vec![Action { id: "copy".into(), label: "Copy".into() }, Action { id: "done".into(), label: "Finish without copying".into() }],
                }];
                match query.mode.as_deref() {
                    Some("rich" | "invalid-rich") => ResponseMessage::PresentedResults {
                        items,
                        presentation: ListPresentation {
                            groups: vec![Group { id: "section".into(), title: "Fixture section".into(), subtitle: None,
                                result_ids: vec![if query.mode.as_deref() == Some("rich") { "answer" } else { "unknown" }.into()] }],
                            ..Default::default()
                        },
                    },
                    _ => ResponseMessage::Results { items },
                }
            }
            RequestMessage::Invoke(invocation) => ResponseMessage::Invoked { outcome: if invocation.action_id == "done" { Outcome::Done } else { Outcome::CopyText("fixture answer".into()) } },
            RequestMessage::Shutdown => {
                write_frame(&mut output, &Response { id: request.id, message: ResponseMessage::Ack })?;
                return Ok(());
            }
            RequestMessage::Cancel { .. } => ResponseMessage::Ack,
        };
        let response_id = if id.ends_with("badid") && request.id > 1 { request.id + 1 } else { request.id };
        write_frame(&mut output, &Response { id: response_id, message })?;
    }
    Ok(())
}
