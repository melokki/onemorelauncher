//! Test-only native peer. Never installed or linked into either desktop binary.
use oml_plugin_sdk::{
    PROTOCOL_VERSION,
    framing::{read_frame, write_frame},
    presentation::{Accessory, Filter, FilterOption, Group, Icon, ListPresentation, RowPresentation, Summary, SummaryItem, Tone},
    protocol::{Action, Outcome, Query, Request, RequestMessage, Response, ResponseMessage, SearchResult},
};
use std::{io::{self, Write}, time::Duration};

fn main() -> io::Result<()> {
    let directory = std::env::current_dir()?;
    let id = directory.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut query_count = 0_u64;
    while let Some(request) = read_frame::<Request>(&mut input)? {
        let message = match request.message {
            RequestMessage::Hello { .. } => ResponseMessage::Ready {
                protocol: PROTOCOL_VERSION,
                plugin_id: if id.ends_with("wrong") { "org.example.other" } else { id }.into(),
            },
            RequestMessage::Query(query) => {
                query_count += 1;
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
                    id: "answer".into(), title: if query.text.is_empty() && query.mode.as_deref() == Some("schedule") { "Fixture schedule".into() } else { query.text.clone() }, subtitle: if query.mode.as_deref() == Some("schedule") {
                        Some(format!("Process {} · query {}", std::process::id(), query_count))
                    } else { query.settings.get("precision").map(|value| format!("{value:?}")) }, preview: None,
                    actions: vec![Action { id: "copy".into(), label: "Copy".into() }, Action { id: "done".into(), label: "Finish without copying".into() }],
                }];
                match query.mode.as_deref() {
                    Some("agenda-preview") => agenda_preview(&query),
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

// Fictional data only. This exercises the generic presentation contract, not
// EventKit, conferencing or a production calendar provider.
fn agenda_preview(query: &Query) -> ResponseMessage {
    let data = [
        ("Today", "09:00 – 09:30", "Team stand-up", true, 8),
        ("Today", "11:00 – 12:00", "Technical review", true, 5),
        ("Today", "14:30 – 15:00", "Project refinement", false, 12),
        ("Today", "16:00 – 16:30", "Planning", false, 4),
        ("Tomorrow", "All day", "Out of office", false, 0),
        ("Tomorrow", "10:00 – 10:30", "Team stand-up", false, 8),
        ("Tomorrow", "13:00 – 14:00", "Design review", false, 6),
        ("Tomorrow", "15:00 – 15:30", "Project sync", false, 4),
        ("Later", "09:00 – 09:30", "Team stand-up", false, 8),
        ("Later", "11:00 – 12:00", "Architecture review", false, 5),
        ("Later", "14:00 – 15:00", "Sprint review", false, 12),
        ("Later", "16:00 – 16:30", "Planning", false, 4),
    ];
    let mut list = ListPresentation {
        search_placeholder: Some("Filter events…".into()),
        summary: Some(Summary { title: "Your schedule".into(), subtitle: Some("4 fictional events today".into()),
            secondary: Some(SummaryItem { label: "Next up".into(), value: "Project refinement".into(), detail: Some("14:30".into()) }) }),
        filters: vec![Filter { id: "calendar".into(), label: "Calendar".into(), selected: "all".into(),
            options: vec![FilterOption { id: "all".into(), label: "All calendars".into() }, FilterOption { id: "work".into(), label: "Work".into() }] }],
        ..Default::default()
    };
    let needle = query.text.trim().to_lowercase();
    let mut items = Vec::new();
    for (index, (day, time, title, past, people)) in data.into_iter().enumerate() {
        if items.len() >= usize::from(query.limit) { break; }
        if !title.to_lowercase().contains(&needle) { continue; }
        let id = format!("event-{index}");
        if list.groups.last().is_none_or(|group| group.title != day) {
            list.groups.push(Group { id: day.to_lowercase(), title: day.into(), subtitle: None, result_ids: Vec::new() });
        }
        list.groups.last_mut().expect("group created above").result_ids.push(id.clone());
        let tone = if past { Tone::Muted } else { Tone::Normal };
        let accessories = if people == 0 { Vec::new() } else { vec![
            Accessory { icon: Some(Icon::People), text: Some(people.to_string()), tone },
            Accessory { icon: Some(Icon::Video), text: None, tone },
        ] };
        list.rows.push(RowPresentation { result_id: id.clone(), leading_icon: Some(if past { Icon::CheckCircle } else { Icon::Circle }),
            marker_rgb: Some([230, 145, 85]), leading_text: Some(time.into()), tone, accessories });
        items.push(SearchResult { id, title: title.into(), subtitle: None, preview: Some(format!("Fictional event · {day} · {time}")),
            actions: vec![Action { id: "copy".into(), label: "Copy sample".into() }, Action { id: "done".into(), label: "Finish without copying".into() }] });
    }
    ResponseMessage::PresentedResults { items, presentation: list }
}
