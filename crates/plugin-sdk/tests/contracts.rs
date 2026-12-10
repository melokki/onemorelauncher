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
    let query = Request { id: 2, message: RequestMessage::Query(Query { text: "a\nb".into(), mode: Some("recipes".into()), limit: 6, context: Some(InvocationContext { cwd: Some("/tmp/project".into()), ..Default::default() }), settings: Default::default(), filters: Default::default() }) };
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
    let mut request = Request { id: 1, message: RequestMessage::Query(Query { text: "test".into(), mode: None, limit: 6, context: None, settings: Default::default(), filters: Default::default() }) };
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

#[test]
fn settings_schema_validates_and_resolves_defaults() {
    use oml_plugin_sdk::settings::{Kind, Setting, Value, Values, resolve, validate_schema};
    let schema = vec![Setting {
        id: "precision".into(), label: "Precision".into(), description: String::new(),
        kind: Kind::Integer { min: 1, max: 15 }, default: Value::Integer(8),
    }, Setting {
        id: "angle".into(), label: "Angle".into(), description: String::new(),
        kind: Kind::Select { options: vec!["degrees".into(), "radians".into()] }, default: Value::Text("degrees".into()),
    }];
    assert!(validate_schema(&schema).is_ok());
    let mut overrides = Values::new();
    assert_eq!(resolve(&schema, &overrides).unwrap()["precision"], Value::Integer(8));
    overrides.insert("precision".into(), Value::Integer(12));
    assert_eq!(resolve(&schema, &overrides).unwrap()["precision"], Value::Integer(12));
    overrides.insert("precision".into(), Value::Integer(16));
    assert!(resolve(&schema, &overrides).is_err());
    overrides.insert("precision".into(), Value::Boolean(true));
    assert!(resolve(&schema, &overrides).is_err());
    overrides.clear();
    overrides.insert("removed".into(), Value::Boolean(true));
    assert!(resolve(&schema, &overrides).is_err());
    let mut invalid = schema.clone();
    invalid[1].id = invalid[0].id.clone();
    assert!(validate_schema(&invalid).is_err());
    invalid = schema;
    invalid[1].default = Value::Text("unknown".into());
    assert!(validate_schema(&invalid).is_err());
}

#[test]
fn settings_are_optional_in_existing_wire_queries() {
    use oml_plugin_sdk::settings::Value;
    let old = r#"{"id":2,"message":{"type":"query","data":{"text":"hi","mode":null,"limit":6,"context":null}}}"#;
    let mut request: Request = serde_json::from_str(old).unwrap();
    assert_eq!(serde_json::to_string(&request).unwrap(), old);
    if let RequestMessage::Query(query) = &mut request.message {
        query.settings.insert("precision".into(), Value::Integer(12));
    }
    assert!(request.validate().is_ok());
    let encoded = serde_json::to_string(&request).unwrap();
    assert!(encoded.contains(r#""settings":{"precision":{"Integer":12}}"#));
    assert_eq!(serde_json::from_str::<Request>(&encoded).unwrap(), request);
}

#[test]
fn commands_are_optional_and_legacy_manifest_encoding_is_unchanged() {
    let manifest = Manifest::from_reader(EXAMPLE.as_bytes()).unwrap();
    assert!(manifest.commands.is_empty());
    assert!(!ron::to_string(&manifest).unwrap().contains("commands:"));
    assert!(manifest.command("schedule").is_none());
}

#[test]
fn declared_commands_round_trip_and_default_to_no_shortcut() {
    let input = r#"(id: "org.example.agenda", name: "Agenda", version: "0.1.0", publisher: "Tests", description: "Schedule", protocol: 1, executable: "peer", lifecycle: OnDemand, activation: [Explicit], commands: [(id: "schedule", title: "Open Agenda", description: "View schedule", mode: "agenda-view"), (id: "today", title: "Today", description: "View today", mode: "today", global_shortcut: true)])"#;
    let manifest = Manifest::from_reader(input.as_bytes()).unwrap();
    let command = manifest.command("schedule").unwrap();
    assert_eq!(command.mode, "agenda-view");
    assert!(!command.global_shortcut);
    assert!(manifest.command("today").unwrap().global_shortcut);
    assert_eq!(manifest, Manifest::from_reader(ron::to_string(&manifest).unwrap().as_bytes()).unwrap());
    let unknown = input.replace("global_shortcut: true", "shortcut: true");
    assert!(Manifest::from_reader(unknown.as_bytes()).is_err());
}

#[test]
fn command_validation_rejects_ambiguous_or_unbounded_declarations() {
    use oml_plugin_sdk::manifest::{Activation, PluginCommand, MAX_COMMANDS};
    let mut base = Manifest::from_reader(EXAMPLE.as_bytes()).unwrap();
    base.commands.push(PluginCommand {
        id: "schedule".into(), title: "Open Agenda".into(), description: "View schedule".into(), mode: "agenda-view".into(), global_shortcut: true,
    });
    assert!(base.validate().is_ok());
    let mut invalid = base.clone();
    invalid.commands.push(base.commands[0].clone());
    assert!(invalid.validate().is_err());
    for id in ["", "../bad", "Upper", "bad mode"] {
        let mut invalid = base.clone();
        invalid.commands[0].id = id.into();
        assert!(invalid.validate().is_err());
        let mut invalid = base.clone();
        invalid.commands[0].mode = id.into();
        assert!(invalid.validate().is_err());
    }
    let mut invalid = base.clone();
    invalid.commands[0].title = " ".into();
    assert!(invalid.validate().is_err());
    let mut invalid = base.clone();
    invalid.commands[0].description = "a".repeat(513);
    assert!(invalid.validate().is_err());
    let mut invalid = base.clone();
    invalid.commands[0].title = "Open\nAgenda".into();
    assert!(invalid.validate().is_err());
    let mut invalid = base.clone();
    invalid.commands = (0..=MAX_COMMANDS).map(|i| PluginCommand { id: format!("cmd-{i}"), ..base.commands[0].clone() }).collect();
    assert!(invalid.validate().is_err());
    let mut invalid = base.clone();
    invalid.activation = vec![Activation::Prefix("agenda".into())];
    assert!(invalid.validate().is_err());
    let mut invalid = base;
    invalid.lifecycle = Lifecycle::Background;
    invalid.capabilities.push(Capability::Background);
    assert!(invalid.validate().is_err());
}

#[test]
fn filter_selections_round_trip_without_changing_legacy_queries() {
    let old = r#"{"id":2,"message":{"type":"query","data":{"text":"hi","mode":null,"limit":6,"context":null}}}"#;
    let mut request: Request = serde_json::from_str(old).unwrap();
    assert_eq!(serde_json::to_string(&request).unwrap(), old);
    let RequestMessage::Query(query) = &mut request.message else { panic!("expected query"); };
    query.filters.insert("calendar".into(), "work".into());
    assert!(request.validate().is_ok());
    let encoded = serde_json::to_string(&request).unwrap();
    assert_eq!(serde_json::from_str::<Request>(&encoded).unwrap(), request);
    let RequestMessage::Query(query) = &mut request.message else { panic!("expected query"); };
    query.filters.insert("invalid id".into(), "work".into());
    assert!(request.validate().is_err());
}

#[test]
fn dynamic_settings_require_explicit_foreground_text_fields() {
    use oml_plugin_sdk::settings::{Kind, Setting, Value};
    let mut manifest = Manifest::from_reader(EXAMPLE.as_bytes()).unwrap();
    manifest.activation = vec![oml_plugin_sdk::manifest::Activation::Explicit];
    manifest.settings.push(Setting { id: "source".into(), label: "Source".into(), description: String::new(),
        kind: Kind::Text { max_bytes: 256 }, default: Value::Text(String::new()) });
    manifest.dynamic_settings.push("source".into());
    assert!(manifest.validate().is_err());
    manifest.settings_mode = Some("settings".into());
    assert!(manifest.validate().is_ok());
    let serialized = ron::to_string(&manifest).unwrap();
    assert_eq!(Manifest::from_reader(serialized.as_bytes()).unwrap(), manifest);
    manifest.dynamic_settings.push("source".into());
    assert!(manifest.validate().is_err());
}
