use oml_plugin_sdk::{
    framing::{read_frame, write_frame},
    protocol::{InvocationContext, Query, Request, RequestMessage},
    terminal::TmuxTarget,
};
use std::io::Cursor;

fn target() -> TmuxTarget {
    TmuxTarget {
        socket: "/tmp/tmux-1000/default".into(),
        server_pid: 1234,
        client: Some("/dev/pts/2".into()),
        session: "$1".into(),
        window: "@2".into(),
        pane: "%3".into(),
        cwd: "/home/me/My Project".into(),
    }
}

#[test]
fn terminal_context_round_trips_without_changing_protocol() {
    let target = target();
    let mut context = target.to_invocation().unwrap();
    context.arguments.insert("recipes.source".into(), "personal".into());
    let request = Request { id: 2, message: RequestMessage::Query(Query {
        text: "search".into(), mode: Some("tabs".into()), limit: 6,
        context: Some(context), settings: Default::default(), filters: Default::default(),
    }) };
    request.validate().unwrap();
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &request).unwrap();
    let decoded = read_frame::<Request>(&mut Cursor::new(bytes)).unwrap().unwrap();
    assert_eq!(decoded, request);
    let RequestMessage::Query(query) = decoded.message else { panic!("expected query"); };
    assert_eq!(TmuxTarget::from_invocation(query.context.as_ref()).unwrap(), Some(target));
}

#[test]
fn absence_is_distinct_from_partial_or_unknown_context() {
    assert_eq!(TmuxTarget::from_invocation(None).unwrap(), None);
    let mut generic = InvocationContext { cwd: Some("/tmp".into()), ..Default::default() };
    generic.arguments.insert("pane".into(), "%3".into());
    assert_eq!(TmuxTarget::from_invocation(Some(&generic)).unwrap(), None);
    for key in ["terminal.backend", "terminal.socket", "terminal.server-pid", "terminal.session", "terminal.window", "terminal.pane"] {
        let mut context = target().to_invocation().unwrap();
        context.arguments.remove(key);
        assert!(TmuxTarget::from_invocation(Some(&context)).is_err(), "missing {key}");
    }
    let mut context = target().to_invocation().unwrap();
    context.cwd = None;
    assert!(TmuxTarget::from_invocation(Some(&context)).is_err());
    for (key, value) in [("terminal.backend", "other"), ("terminal.unknown", "value"), ("terminal.server-pid", "0"), ("terminal.server-pid", "+12"), ("terminal.pane", "other"), ("terminal.window", "%3"), ("terminal.socket", "relative"), ("terminal.session", "$4294967296"), ("terminal.client", "")] {
        let mut context = target().to_invocation().unwrap();
        context.arguments.insert(key.into(), value.into());
        assert!(TmuxTarget::from_invocation(Some(&context)).is_err(), "accepted {key}={value}");
    }
}

#[test]
fn optional_client_and_invalid_local_construction() {
    let mut target = target();
    target.client = None;
    let context = target.to_invocation().unwrap();
    assert!(!context.arguments.contains_key("terminal.client"));
    assert_eq!(TmuxTarget::from_invocation(Some(&context)).unwrap(), Some(target.clone()));
    target.cwd = "relative".into();
    assert!(target.to_invocation().is_err());
    target.cwd = "/tmp".into();
    target.client = Some("/dev/pts/2\n".into());
    assert!(target.to_invocation().is_err());
}
