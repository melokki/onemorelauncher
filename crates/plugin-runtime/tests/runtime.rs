#![cfg(feature = "test-peer")]
use oml_plugin_runtime::{Approval, Cancellation, Package, Session, discover};
use oml_plugin_sdk::{manifest::Capability, protocol::{Invocation, Outcome, Query}};
use std::{fs, io, path::PathBuf, sync::atomic::{AtomicUsize, Ordering}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Fixture { root: PathBuf, id: String }
impl Fixture {
    fn new(name: &str, lifecycle: &str, caps: &str) -> Self {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("oml-runtime-{}-{nonce}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let id = format!("org.example.{name}");
        let directory = root.join(&id);
        fs::create_dir_all(&directory).unwrap();
        fs::copy(env!("CARGO_BIN_EXE_oml-runtime-test-peer"), directory.join("peer")).unwrap();
        fs::write(directory.join("plugin.ron"), format!(r#"(id: "{id}", name: "Fixture", version: "0.1.0", publisher: "Tests", description: "Native test peer", protocol: 1, executable: "peer", lifecycle: {lifecycle}, capabilities: [{caps}], activation: [Explicit])"#)).unwrap();
        Self { root, id }
    }
    fn package(&self) -> Package { Package::load(&self.root, &self.id).unwrap() }
    fn start(&self, caps: Vec<Capability>, timeout: Duration) -> Session {
        Session::start(&self.package(), Approval { enabled: true, capabilities: caps }, timeout, &Cancellation::default()).unwrap()
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }
fn query(text: &str) -> Query { Query { text: text.into(), mode: None, limit: 6, context: None, settings: Default::default(), filters: Default::default() } }
fn invocation(id: u64) -> Invocation { Invocation { query_id: id, result_id: "answer".into(), action_id: "copy".into() } }
const NORMAL: Duration = Duration::from_secs(3);

#[test]
fn discovers_without_starting_and_rejects_disabled_or_background() {
    let fixture = Fixture::new("normal", "OnDemand", "ClipboardWrite");
    let found = discover(&fixture.root).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1.as_ref().unwrap().manifest().id, fixture.id);
    assert!(Session::start(&fixture.package(), Approval::default(), NORMAL, &Cancellation::default()).is_err());
    let background = Fixture::new("background", "Background", "Background");
    assert!(Session::start(&background.package(), Approval { enabled: true, capabilities: vec![Capability::Background] }, NORMAL, &Cancellation::default()).is_err());
    assert!(Session::start(&fixture.package(), Approval { enabled: true, capabilities: vec![Capability::OpenUrl] }, NORMAL, &Cancellation::default()).is_err());
    let path = fixture.root.join(&fixture.id).join("peer");
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink("/bin/sh", path).unwrap();
    assert!(Package::load(&fixture.root, &fixture.id).is_err());
}

#[test]
fn named_mode_accepts_an_empty_query_without_changing_protocol() {
    let fixture = Fixture::new("normal", "OnDemand", "ClipboardWrite");
    let mut session = fixture.start(vec![Capability::ClipboardWrite], NORMAL);
    let cancel = Cancellation::default();
    let batch = session.query(Query { mode: Some("schedule".into()), ..query("") }, &cancel).unwrap();
    assert_eq!(batch.items[0].title, "Fixture schedule");
}

#[test]
fn handshake_query_latest_action_and_shutdown() {
    let fixture = Fixture::new("normal", "Session", "ClipboardWrite");
    let mut session = fixture.start(vec![Capability::ClipboardWrite], NORMAL);
    let cancel = Cancellation::default();
    let first = session.query(query("first"), &cancel).unwrap();
    let second = session.query(query("second"), &cancel).unwrap();
    assert_eq!(second.items[0].title, "second");
    assert!(session.invoke(invocation(first.query_id), &cancel).is_err());
    assert_eq!(session.invoke(invocation(second.query_id), &cancel).unwrap(), Outcome::CopyText("fixture answer".into()));
    assert!(session.invoke(invocation(second.query_id), &cancel).is_err());
    session.shutdown().unwrap();
}

#[test]
fn rejects_unauthorized_context_and_effects() {
    let fixture = Fixture::new("normal", "OnDemand", "ClipboardWrite, InvocationContext");
    let mut session = fixture.start(vec![], NORMAL);
    let cancel = Cancellation::default();
    let mut context_query = query("private");
    context_query.context = Some(Default::default());
    assert!(session.query(context_query, &cancel).is_err());
    let batch = session.query(query("public"), &cancel).unwrap();
    assert_eq!(session.invoke(invocation(batch.query_id), &cancel).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(session.pid(), None);
}

#[test]
fn terminal_target_reaches_only_an_approved_peer_and_replaces_the_lease() {
    use oml_plugin_sdk::terminal::TmuxTarget;
    let fixture = Fixture::new("terminal", "Session", "InvocationContext");
    let cancel = Cancellation::default();
    let mut target = TmuxTarget { socket: "/tmp/tmux-1000/default".into(), server_pid: 1234,
        client: None, session: "$1".into(), window: "@2".into(), pane: "%3".into(), cwd: "/tmp/My Project".into() };
    let mut request = Query { mode: Some("terminal-context".into()), context: Some(target.to_invocation().unwrap()), ..query("") };
    let mut denied = fixture.start(vec![], NORMAL);
    assert_eq!(denied.query(request.clone(), &cancel).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    denied.shutdown().unwrap();
    let mut session = fixture.start(vec![Capability::InvocationContext], NORMAL);
    let first = session.query(request.clone(), &cancel).unwrap();
    assert_eq!(first.items[0].title, "%3");
    assert_eq!(first.items[0].subtitle.as_deref(), Some("/tmp/My Project"));
    target.pane = "%4".into();
    request.context = Some(target.to_invocation().unwrap());
    let second = session.query(request.clone(), &cancel).unwrap();
    assert_eq!(second.items[0].title, "%4");
    let action = |query_id| Invocation { query_id, result_id: "answer".into(), action_id: "done".into() };
    assert!(session.invoke(action(first.query_id), &cancel).is_err());
    assert_eq!(session.invoke(action(second.query_id), &cancel).unwrap(), Outcome::Done);
    request.context = None;
    assert!(session.query(request, &cancel).unwrap().items.is_empty());
    session.shutdown().unwrap();
}

#[test]
fn wrong_handshake_is_rejected() {
    let fixture = Fixture::new("wrong", "OnDemand", "");
    assert!(Session::start(&fixture.package(), Approval { enabled: true, capabilities: vec![] }, NORMAL, &Cancellation::default()).is_err());
}

#[test]
fn crashes_and_invalid_responses_close_the_connection() {
    for name in ["crash", "malformed", "oversized", "badid"] {
        let fixture = Fixture::new(name, "OnDemand", "");
        let mut session = fixture.start(vec![], NORMAL);
        assert!(session.query(query("test"), &Cancellation::default()).is_err());
        assert_eq!(session.pid(), None);
    }
}

#[test]
fn timeout_applies_even_to_trickling_responses() {
    for name in ["timeout", "trickle"] {
        let fixture = Fixture::new(name, "OnDemand", "");
        let mut session = fixture.start(vec![], Duration::from_secs(1));
        let start = Instant::now();
        assert_eq!(session.query(query("test"), &Cancellation::default()).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < NORMAL);
        assert_eq!(session.pid(), None);
    }
}

#[test]
fn cancellation_stops_inflight_query() {
    let fixture = Fixture::new("timeout", "OnDemand", "");
    let mut session = fixture.start(vec![], NORMAL);
    let cancel = Cancellation::default();
    let worker_token = cancel.clone();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        worker_token.cancel();
    });
    assert!(session.query(query("cancel"), &cancel).is_err());
    worker.join().unwrap();
    assert_eq!(session.pid(), None);
}

#[test]
fn secondary_action_uses_its_own_id() {
    let fixture = Fixture::new("normal", "OnDemand", "ClipboardWrite");
    let cancel = Cancellation::default();
    let mut session = fixture.start(vec![], NORMAL);
    let batch = session.query(query("two actions"), &cancel).unwrap();
    assert_eq!(batch.items[0].actions.len(), 2);
    let mut selected = invocation(batch.query_id);
    selected.action_id = "done".into();
    assert_eq!(session.invoke(selected, &cancel).unwrap(), Outcome::Done);
}

#[test]
fn effective_settings_are_delivered_and_invalid_values_rejected() {
    use oml_plugin_sdk::settings::Value;
    let fixture = Fixture::new("settings", "OnDemand", "");
    let path = fixture.root.join(&fixture.id).join("plugin.ron");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{}, settings: [(id: \"precision\", label: \"Precision\", kind: Integer(min: 1, max: 15), default: Integer(8))])", source.strip_suffix(')').unwrap())).unwrap();
    let mut session = fixture.start(vec![], NORMAL);
    let cancel = Cancellation::default();
    assert_eq!(session.query(query("default"), &cancel).unwrap().items[0].subtitle.as_deref(), Some("Integer(8)"));
    let mut custom = query("custom");
    custom.settings.insert("precision".into(), Value::Integer(12));
    assert_eq!(session.query(custom.clone(), &cancel).unwrap().items[0].subtitle.as_deref(), Some("Integer(12)"));
    custom.settings.insert("precision".into(), Value::Integer(16));
    assert!(session.query(custom, &cancel).is_err());
}

#[cfg(feature = "dev-tools")]
#[test]
fn startup_timings_separate_process_creation_and_handshake() {
    let fixture = Fixture::new("normal", "OnDemand", "");
    let before = Instant::now();
    let session = fixture.start(vec![], NORMAL);
    let (spawn, handshake) = session.startup_timings();
    assert!(spawn + handshake <= before.elapsed());
    session.shutdown().unwrap();
}

#[test]
fn rich_results_preserve_existing_action_authorization_and_legacy_results() {
    let fixture = Fixture::new("normal", "OnDemand", "ClipboardWrite");
    let mut session = fixture.start(vec![Capability::ClipboardWrite], NORMAL);
    let cancel = Cancellation::default();
    let legacy = session.query(query("legacy"), &cancel).unwrap();
    assert!(legacy.presentation.is_none());
    let rich = session.query(Query { mode: Some("rich".into()), ..query("presented") }, &cancel).unwrap();
    assert_eq!(rich.presentation.unwrap().groups[0].result_ids, ["answer"]);
    assert!(session.invoke(invocation(legacy.query_id), &cancel).is_err());
    assert_eq!(session.invoke(invocation(rich.query_id), &cancel).unwrap(), Outcome::CopyText("fixture answer".into()));
}

#[test]
fn invalid_presentation_closes_connection() {
    let fixture = Fixture::new("normal", "OnDemand", "");
    let mut session = fixture.start(vec![], NORMAL);
    let cancel = Cancellation::default();
    let result = session.query(Query { mode: Some("invalid-rich".into()), ..query("presented") }, &cancel);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(session.pid(), None);
}

#[test]
fn agenda_preview_is_bounded_grouped_and_filterable() {
    let fixture = Fixture::new("normal", "OnDemand", "ClipboardWrite");
    let mut session = fixture.start(vec![Capability::ClipboardWrite], NORMAL);
    let cancel = Cancellation::default();
    let request = |text| Query { mode: Some("agenda-preview".into()), limit: 64, ..query(text) };
    let all = session.query(request(""), &cancel).unwrap();
    assert_eq!(all.items.len(), 12);
    let list = all.presentation.unwrap();
    assert_eq!(list.groups.len(), 3);
    assert_eq!(list.rows.len(), 12);
    assert_eq!(list.search_placeholder.as_deref(), Some("Filter events…"));
    let filtered = session.query(request("stand-up"), &cancel).unwrap();
    assert_eq!(filtered.items.len(), 3);
    assert_eq!(filtered.presentation.unwrap().groups.len(), 3);
    let empty = session.query(request("not present"), &cancel).unwrap();
    assert!(empty.items.is_empty());
    assert!(empty.presentation.unwrap().groups.is_empty());
    let bounded = session.query(Query { limit: 2, ..request("") }, &cancel).unwrap();
    assert_eq!(bounded.items.len(), 2);
    assert_eq!(bounded.presentation.unwrap().groups[0].result_ids.len(), 2);
}

#[test]
fn session_process_survives_empty_results_and_successful_actions() {
    let fixture = Fixture::new("normal", "Session", "ClipboardWrite");
    let mut session = fixture.start(vec![Capability::ClipboardWrite], NORMAL);
    let cancel = Cancellation::default();
    let pid = session.pid().unwrap();
    let request = |text| Query { mode: Some("schedule".into()), ..query(text) };
    let first = session.query(request(""), &cancel).unwrap();
    assert_eq!(first.items[0].subtitle.as_deref(), Some(format!("Process {pid} · query 1").as_str()));
    let empty = session.query(Query { mode: Some("agenda-preview".into()), ..query("no matching event") }, &cancel).unwrap();
    assert!(empty.items.is_empty());
    assert!(session.invoke(invocation(first.query_id), &cancel).is_err());
    let third = session.query(request("filtered"), &cancel).unwrap();
    assert_eq!(third.items[0].subtitle.as_deref(), Some(format!("Process {pid} · query 3").as_str()));
    assert_eq!(session.invoke(invocation(third.query_id), &cancel).unwrap(), Outcome::CopyText("fixture answer".into()));
    let fourth = session.query(request(""), &cancel).unwrap();
    assert_eq!(fourth.items[0].subtitle.as_deref(), Some(format!("Process {pid} · query 4").as_str()));
    assert_eq!(session.pid(), Some(pid));
    session.shutdown().unwrap();
}

#[test]
fn grid_paging_uses_the_current_result_lease_and_reuses_the_peer() {
    let fixture = Fixture::new("normal", "Session", "");
    let mut session = fixture.start(vec![], NORMAL);
    let cancel = Cancellation::default();
    let pid = session.pid();
    let request = |text| Query { mode: Some("grid-preview".into()), limit: 64, ..query(text) };
    let first = session.query(request(""), &cancel).unwrap();
    assert_eq!(first.items.len(), 36);
    assert_eq!(first.presentation.as_ref().unwrap().grid.as_ref().unwrap().cells.len(), 42);
    let action = Invocation { query_id: first.query_id, result_id: "nav-next".into(), action_id: "grid-page-2".into() };
    assert_eq!(session.invoke(action.clone(), &cancel).unwrap(), Outcome::ReplaceQuery("2".into()));
    assert!(session.invoke(action, &cancel).is_err());
    let next = session.query(request("2"), &cancel).unwrap();
    assert_eq!(next.presentation.unwrap().summary.unwrap().title, "Sample page 3");
    let day = Invocation { query_id: next.query_id, result_id: "cell-11".into(), action_id: "grid-day-2-11".into() };
    assert_eq!(session.invoke(day, &cancel).unwrap(), Outcome::ReplaceQuery("day-2-11".into()));
    let list = session.query(request("day-2-11"), &cancel).unwrap();
    assert!(list.presentation.as_ref().unwrap().grid.is_none());
    let back = Invocation { query_id: list.query_id, result_id: "back-grid".into(), action_id: "grid-page-2".into() };
    assert_eq!(session.invoke(back, &cancel).unwrap(), Outcome::ReplaceQuery("2".into()));
    assert!(session.query(request("2"), &cancel).unwrap().presentation.unwrap().grid.is_some());
    assert_eq!(session.pid(), pid);
}

#[test]
fn rejects_navigation_metadata_for_a_different_query() {
    let fixture = Fixture::new("normal", "Session", "ClipboardWrite");
    let mut session = fixture.start(vec![Capability::ClipboardWrite], NORMAL);
    let request = Query { mode: Some("invalid-navigation".into()), ..query("unrelated") };
    assert!(session.query(request, &Cancellation::default()).is_err());
    assert_eq!(session.pid(), None);
}
