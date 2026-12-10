use oml_config::Paths;
use oml_plugin_config::{Package, load_settings, save_settings};
use oml_plugin_sdk::settings::{Value, Values};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

struct Temp(PathBuf);
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

#[test]
fn settings_persist_separately_and_reject_stale_or_invalid_writes() {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let temp = Temp(std::env::temp_dir().join(format!("oml-plugin-settings-{}-{nonce}", std::process::id())));
    let paths = Paths { config: temp.0.join("config"), state: temp.0.join("state") };
    oml_config::private_directory(&paths.config).unwrap();
    let root = paths.config.join("plugins");
    let id = "org.example.settings";
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    let manifest_text = r#"(id: "org.example.settings", name: "Fixture", version: "0.1.0", publisher: "Tests", description: "Static only", protocol: 1, executable: "peer", lifecycle: OnDemand, activation: [Explicit], settings: [(id: "precision", label: "Precision", kind: Integer(min: 1, max: 15), default: Integer(8))])"#;
    fs::write(dir.join("plugin.ron"), manifest_text).unwrap();
    // Deliberately not an executable program: inspection must not execute it.
    fs::write(dir.join("peer"), "not a program").unwrap();
    fs::set_permissions(dir.join("peer"), fs::Permissions::from_mode(0o700)).unwrap();
    let package = Package::load(&root, id).unwrap();
    let manifest = package.manifest();
    let initial = load_settings(&paths, manifest).unwrap();
    assert_eq!(initial["precision"], Value::Integer(8));
    let mut changed = initial.clone();
    changed.insert("precision".into(), Value::Integer(12));
    save_settings(&paths, manifest, &initial, &changed).unwrap();
    assert_eq!(load_settings(&paths, manifest).unwrap(), changed);
    assert!(save_settings(&paths, manifest, &initial, &initial).is_err());
    let mut invalid = changed.clone();
    invalid.insert("precision".into(), Value::Integer(100));
    assert!(save_settings(&paths, manifest, &changed, &invalid).is_err());
    let path = paths.config.join("plugin-settings/org.example.settings.ron");
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::read_to_string(dir.join("plugin.ron")).unwrap(), manifest_text);
    save_settings(&paths, manifest, &changed, &Values::new()).unwrap();
    assert_eq!(load_settings(&paths, manifest).unwrap(), initial);
    fs::write(&path, "corrupt").unwrap();
    assert!(load_settings(&paths, manifest).is_err());
    assert!(save_settings(&paths, manifest, &initial, &changed).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "corrupt");
}

#[test]
fn shortcut_requires_current_approval_and_opt_in() {
    use oml_plugin_config::{approvals::Approvals, shortcut_eligible};
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let temp = Temp(std::env::temp_dir().join(format!("oml-shortcut-{}-{nonce}", std::process::id())));
    let paths = Paths { config: temp.0.join("config"), state: temp.0.join("state") };
    oml_config::private_directory(&paths.config).unwrap();
    let id = "org.example.fixture";
    let dir = paths.config.join("plugins").join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("plugin.ron"), include_bytes!("../../../examples/plugin-fixture/plugin.ron")).unwrap();
    fs::write(dir.join("peer"), "not a program").unwrap();
    fs::set_permissions(dir.join("peer"), fs::Permissions::from_mode(0o700)).unwrap();
    let package = Package::load(&paths.config.join("plugins"), id).unwrap();
    let manifest = package.manifest();
    assert!(!shortcut_eligible(&paths, id, "schedule"));
    let mut approvals = Approvals::load(&paths).unwrap();
    approvals.enable(&paths, manifest).unwrap();
    assert!(shortcut_eligible(&paths, id, "schedule"));
    assert!(!shortcut_eligible(&paths, id, "missing"));
    let mut changed = manifest.clone();
    changed.commands[0].global_shortcut = false;
    fs::write(dir.join("plugin.ron"), oml_config::encode(&changed).unwrap()).unwrap();
    assert!(!shortcut_eligible(&paths, id, "schedule"));
    fs::write(dir.join("plugin.ron"), oml_config::encode(manifest).unwrap()).unwrap();
    approvals.revoke(&paths, id).unwrap();
    assert!(!shortcut_eligible(&paths, id, "schedule"));
}
