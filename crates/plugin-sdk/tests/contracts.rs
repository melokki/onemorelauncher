use oml_plugin_sdk::{PROTOCOL_VERSION, framing::{MAX_FRAME_BYTES, read_frame, write_frame}, manifest::{Manifest, Lifecycle, Capability}, protocol::{Request, RequestMessage, Response, ResponseMessage, Query, InvocationContext}};
use std::io::Cursor;

const EXAMPLE: &str = include_str!("../examples/manifest.ron");

#[test]
fn static_manifest_round_trip() {
    let manifest = Manifest::from_reader(EXAMPLE.as_bytes()).unwrap();
    let serialized = ron::to_string(&manifest).unwrap();
    assert_eq!(manifest, Manifest::from_reader(serialized.as_bytes()).unwrap());
}

#[test]
fn rejects_unsafe_or_incompatible_manifests() {
    let base = Manifest::from_reader(EXAMPLE.as_bytes()).unwrap();
    for executable in ["../escape", "/bin/sh", "a/b", "a.b", "a\\b", ""] {
        let mut m = base.clone();
        m.executable = executable.into();
        assert!(m.validate().is_err(), "accepted {executable}");
    }
    let mut m = base.clone();
    m.protocol = PROTOCOL_VERSION + 1;
    assert!(m.validate().is_err());
    let mut m = base.clone();
    m.lifecycle = Lifecycle::Background;
    assert!(m.validate().is_err());
    m.capabilities.push(Capability::Background);
    assert!(m.validate().is_ok());
    let mut m = base;
    m.version = "not-semver".into();
    assert!(m.validate().is_err());
    assert!(Manifest::from_reader(&vec![b' '; 65537][..]).is_err());
}

#[test]
fn stable_json_shape_and_round_trip() {
    let hello = Request { id: 1, message: RequestMessage::Hello { protocol: PROTOCOL_VERSION } };
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &hello).unwrap();
    assert_eq!(String::from_utf8_lossy(&bytes), "{\"id\":1,\"message\":{\"type\":\"hello\",\"data\":{\"protocol\":1}}}\n");
    let query = Request { id: 2, message: RequestMessage::Query(Query { text: "a\nb".into(), mode: Some("recipes".into()), limit: 6, context: Some(InvocationContext { cwd: Some("/tmp/project".into()), ..Default::default() }) }) };
    write_frame(&mut bytes, &query).unwrap();
    let mut reader = Cursor::new(bytes);
    assert_eq!(read_frame::<Request>(&mut reader).unwrap(), Some(hello));
    assert_eq!(read_frame::<Request>(&mut reader).unwrap(), Some(query));
    assert_eq!(read_frame::<Request>(&mut reader).unwrap(), None);
    let response = Response { id: 1, message: ResponseMessage::Ready { protocol: 1, plugin_id: "org.example.test".into() } };
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &response).unwrap();
    assert_eq!(read_frame::<Response>(&mut Cursor::new(bytes)).unwrap(), Some(response));
}

#[test]
fn rejects_invalid_frames_without_unbounded_reads() {
    for bytes in [b"\n".as_slice(), b"{}\n", b"{", b"{\"id\":1,\"message\":{\"type\":\"unknown\"}}\n"] {
        assert!(read_frame::<Request>(&mut Cursor::new(bytes)).is_err());
    }
    let mut reader = Cursor::new(vec![b'x'; MAX_FRAME_BYTES * 2]);
    assert!(read_frame::<Request>(&mut reader).is_err());
    assert_eq!(reader.position(), (MAX_FRAME_BYTES + 1) as u64);
    let mut output = Vec::new();
    assert!(write_frame(&mut output, &"x".repeat(MAX_FRAME_BYTES)).is_err());
    assert!(output.is_empty());
}

#[test]
fn rejects_invalid_context_and_result_batches() {
    use oml_plugin_sdk::protocol::{Action, SearchResult, validate_results};
    let mut request = Request { id: 1, message: RequestMessage::Query(Query { text: "test".into(), mode: None, limit: 6, context: None }) };
    assert!(request.validate().is_ok());
    request.id = 0;
    assert!(request.validate().is_err());
    request.id = 1;
    if let RequestMessage::Query(query) = &mut request.message { query.limit = 65; }
    assert!(request.validate().is_err());
    let result = SearchResult { id: "result-1".into(), title: "Result".into(), subtitle: None, preview: None, actions: vec![Action { id: "copy".into(), label: "Copy".into() }] };
    assert!(validate_results(std::slice::from_ref(&result), 1).is_ok());
    assert!(validate_results(&[result.clone(), result.clone()], 2).is_err());
    let mut invalid = result;
    invalid.actions.push(invalid.actions[0].clone());
    assert!(validate_results(&[invalid], 1).is_err());
}
