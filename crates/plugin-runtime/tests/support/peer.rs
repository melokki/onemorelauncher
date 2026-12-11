//! Test-only native peer. Never installed or linked into either desktop binary.
use oml_plugin_sdk::{
    PROTOCOL_VERSION,
    framing::{read_frame, write_frame},
    presentation::{Accessory, Filter, FilterOption, GridCell, GridControl, GridControlKind, GridPresentation, Group, Icon, ListPresentation, RowPresentation, Summary, SummaryItem, Tone},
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
                    Some("terminal-context") => terminal_context(&query),
                    Some("agenda-preview") => agenda_preview(&query),
                    Some("grid-preview") => grid_preview(&query),
                    Some("invalid-navigation") => ResponseMessage::PresentedResults {
                        items,
                        presentation: ListPresentation { navigation: Some(oml_plugin_sdk::presentation::QueryNavigation {
                            prefix: "scope:".into(), back_query: "parent".into(),
                        }), ..Default::default() },
                    },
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
            RequestMessage::Invoke(invocation) => ResponseMessage::Invoked { outcome: if let Some(page) = invocation.action_id.strip_prefix("grid-page-") { Outcome::ReplaceQuery(page.to_owned()) } else if let Some(day) = invocation.action_id.strip_prefix("grid-day-") { Outcome::ReplaceQuery(format!("day-{day}")) } else if invocation.action_id == "done" { Outcome::Done } else { Outcome::CopyText("fixture answer".into()) } },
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

// Test-only echo: no terminal lookup or command execution.
fn terminal_context(query: &Query) -> ResponseMessage {
    use oml_plugin_sdk::terminal::TmuxTarget;
    match TmuxTarget::from_invocation(query.context.as_ref()) {
        Ok(Some(target)) => ResponseMessage::Results { items: vec![SearchResult {
            id: "answer".into(), title: target.pane, subtitle: Some(target.cwd),
            preview: Some(format!("{} · {} · {} · {}", target.socket, target.server_pid, target.session, target.window)),
            actions: vec![Action { id: "done".into(), label: "Done".into() }],
        }] },
        Ok(None) => ResponseMessage::Results { items: Vec::new() },
        Err(message) => ResponseMessage::Error {
            code: oml_plugin_sdk::protocol::ErrorCode::InvalidRequest, message: message.into(),
        },
    }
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

// A deliberately synthetic grid, no calendar APIs. Three pages exercise the
// compact view, all 42 positions, decorative blanks, markers and paging.
fn grid_preview(query: &Query) -> ResponseMessage {
    if let Some((page, day)) = query.text.strip_prefix("day-").and_then(|value| value.split_once('-'))
        && let (Ok(page), Ok(day)) = (page.parse::<u8>(), day.parse::<u8>())
        && page <= 2 && (1..=31).contains(&day) {
        return ResponseMessage::PresentedResults {
            items: vec![SearchResult { id: "back-grid".into(), title: "Back to grid".into(), subtitle: None,
                preview: None, actions: vec![Action { id: format!("grid-page-{page}"), label: "Back to grid".into() }] }],
            presentation: ListPresentation { summary: Some(Summary { title: format!("Sample day {day}"),
                subtitle: Some("Fictional list view · no calendar access".into()), secondary: None }), ..Default::default() },
        };
    }
    let page = query.text.parse::<u8>().unwrap_or(1).min(2);
    if query.limit < 36 { return ResponseMessage::Results { items: Vec::new() }; }
    let mut items = Vec::new();
    let cells = (0..42).map(|index| {
        let day = index - i32::from(page) - 1;
        let result_id = (1..=31).contains(&day).then(|| format!("cell-{day}"));
        if let Some(id) = &result_id {
            items.push(SearchResult { id: id.clone(), title: format!("Sample {day}"), subtitle: None,
                preview: None, actions: vec![Action { id: format!("grid-day-{page}-{day}"), label: "Open sample".into() }] });
        }
        GridCell { label: result_id.as_ref().map_or_else(String::new, |_| day.to_string()),
            tone: if index % 7 >= 5 { Tone::Muted } else { Tone::Normal }, highlighted: day == 11 && page == 1,
            markers: if result_id.is_some() && day % 3 == 0 { vec![[230, 145, 85], [100, 160, 220]] } else { Vec::new() }, preview: None, result_id }
    }).collect();
    let mut controls = Vec::new();
    for (kind, id, label, target) in [
        (GridControlKind::Previous, "previous", "Previous page", page.saturating_sub(1)),
        (GridControlKind::Next, "next", "Next page", (page + 1).min(2)),
        (GridControlKind::PreviousLarge, "previous-large", "First page", 0),
        (GridControlKind::NextLarge, "next-large", "Last page", 2),
        (GridControlKind::Reset, "reset", "Reset", 1),
    ] {
        let id = format!("nav-{id}");
        items.push(SearchResult { id: id.clone(), title: label.into(), subtitle: None, preview: None,
            actions: vec![Action { id: format!("grid-page-{target}"), label: label.into() }] });
        controls.push(GridControl { kind, result_id: id });
    }
    ResponseMessage::PresentedResults { items, presentation: ListPresentation {
        summary: Some(Summary { title: format!("Sample page {}", page + 1), subtitle: Some("Fictional grid · PgUp / PgDn".into()), secondary: None }),
        preferred_result: Some("cell-11".into()),
        grid: Some(GridPresentation { columns: 7, headings: ["M", "T", "W", "T", "F", "S", "S"].into_iter().map(str::to_owned).collect(), row_headings: Vec::new(), cells, controls, split_preview: false, date_jump: None, recovery: None }),
        ..Default::default()
    } }
}
