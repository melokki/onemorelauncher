//! In-memory routing for approved, statically inspected plugins. No plugin code
//! runs during indexing or routing. The worker revalidates the selected rule.
use oml_config::Paths;
use oml_platform::ipc::PluginActivation;
use oml_plugin_config::{Package, approvals::Approvals, load_settings};
use oml_plugin_sdk::{manifest::{Activation, Lifecycle, Manifest}, settings::{Value, Values}};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Trigger {
    #[default]
    Explicit,
    Prefix(String),
    MathExpression,
}

fn automatic(settings: &Values) -> bool {
    // Host convention: automatic math activation is opt-in in the manifest and
    // requires an explicitly declared, resolved Boolean `automatic` setting.
    matches!(settings.get("automatic"), Some(Value::Boolean(true)))
}

impl Trigger {
    pub fn allowed(&self, manifest: &Manifest, settings: &Values) -> bool {
        match self {
            Self::Explicit => manifest.activation.contains(&Activation::Explicit),
            Self::Prefix(prefix) => manifest.activation.contains(&Activation::Prefix(prefix.clone())),
            Self::MathExpression => manifest.activation.contains(&Activation::MathExpression) && automatic(settings),
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    id: String,
    name: String,
    prefixes: Vec<String>,
    math: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ActivationIndex(Vec<Entry>);

impl ActivationIndex {
    /// Read only approved package IDs, once per visible launcher session.
    /// Malformed, removed and disabled packages do not claim search input.
    pub fn load(paths: &Paths) -> Result<Self, String> {
        let approvals = Approvals::load(paths).map_err(|error| error.to_string())?;
        let root = paths.config.join("plugins");
        let mut entries = Vec::new();
        for id in approvals.enabled_ids() {
            let Ok(package) = Package::load(&root, id) else { continue; };
            let manifest = package.manifest();
            if approvals.capabilities(manifest).is_none() || manifest.lifecycle == Lifecycle::Background { continue; }
            let prefixes: Vec<_> = manifest.activation.iter().filter_map(|rule| match rule {
                Activation::Prefix(prefix) => Some(prefix.clone()),
                _ => None,
            }).collect();
            let math = manifest.activation.contains(&Activation::MathExpression)
                && load_settings(paths, manifest).is_ok_and(|settings| automatic(&settings));
            entries.push(Entry { id: id.into(), name: manifest.name.clone(), prefixes, math });
        }
        Ok(Self(entries))
    }

    pub fn name(&self, id: &str) -> Option<&str> {
        self.0.iter().find(|entry| entry.id == id).map(|entry| entry.name.as_str())
    }

    pub fn route(&self, input: &str) -> Option<(PluginActivation, Trigger)> {
        if self.0.is_empty() || input.starts_with('@') || input.len() > 8192 { return None; }
        let input = input.trim();
        if let Some((prefix, query)) = input.split_once(char::is_whitespace) {
            let prefix = prefix.to_ascii_lowercase();
            let mut matching = self.0.iter().filter(|entry| entry.prefixes.contains(&prefix));
            if let Some(entry) = matching.next() {
                // Ambiguous prefixes never choose a plugin by installation order.
                if matching.next().is_some() || query.trim().is_empty() { return None; }
                return Some((activation(&entry.id, query.trim_start()), Trigger::Prefix(prefix)));
            }
        }
        if !looks_like_math(input) { return None; }
        let mut matching = self.0.iter().filter(|entry| entry.math);
        let entry = matching.next()?;
        if matching.next().is_some() { return None; }
        Some((activation(&entry.id, input), Trigger::MathExpression))
    }
}

fn activation(id: &str, query: &str) -> PluginActivation {
    PluginActivation { plugin: id.into(), command: None, query: query.into(), mode: None, cwd: None, arguments: Default::default() }
}

/// Recognition, not evaluation. Accept only complete arithmetic-looking input;
/// ordinary names, paths, bare numbers, versions and ISO dates stay in search.
/// The plugin remains responsible for evaluating the expression and errors.
fn looks_like_math(input: &str) -> bool {
    if input.is_empty() || input.len() > 1024 || input.chars().any(char::is_control) { return false; }
    let input = input.replace('×', "*").replace('÷', "/").replace('−', "-").replace('π', "pi");
    let b = input.as_bytes();
    if b.len() == 10 && b[4] == b'-' && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) { return false; }
    let mut i = 0;
    let mut depth = 0usize;
    let mut operand = true;
    let mut operation = false;
    while i < b.len() {
        if b[i].is_ascii_whitespace() { i += 1; continue; }
        if operand {
            match b[i] {
                b'+' | b'-' => i += 1,
                b'(' => { depth += 1; i += 1; }
                b'0'..=b'9' | b'.' => {
                    let mut digits = 0;
                    while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; digits += 1; }
                    if b.get(i) == Some(&b'.') {
                        i += 1;
                        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; digits += 1; }
                    }
                    if digits == 0 { return false; }
                    if matches!(b.get(i), Some(b'e' | b'E')) {
                        i += 1;
                        if matches!(b.get(i), Some(b'+' | b'-')) { i += 1; }
                        let start = i;
                        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
                        if start == i { return false; }
                    }
                    operand = false;
                }
                c if c.is_ascii_alphabetic() => {
                    let start = i;
                    while b.get(i).is_some_and(u8::is_ascii_alphabetic) { i += 1; }
                    let name = input[start..i].to_ascii_lowercase();
                    match name.as_str() {
                        "pi" | "e" => operand = false,
                        "sqrt" | "abs" | "sin" | "cos" | "tan" | "ln" | "log" | "exp" | "floor" | "ceil" | "round" => {
                            while b.get(i).is_some_and(u8::is_ascii_whitespace) { i += 1; }
                            if b.get(i) != Some(&b'(') { return false; }
                            i += 1;
                            depth += 1;
                            operation = true;
                        }
                        _ => return false,
                    }
                }
                _ => return false,
            }
        } else {
            match b[i] {
                b'+' | b'-' | b'*' | b'/' | b'%' | b'^' => { operation = true; operand = true; }
                b')' if depth > 0 => depth -= 1,
                _ => return false,
            }
            i += 1;
        }
    }
    operation && !operand && depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, prefix: &str, math: bool) -> Entry {
        Entry { id: id.into(), name: id.into(), prefixes: vec![prefix.into()], math }
    }

    #[test]
    fn math_is_conservative() {
        for text in ["128*32", "2 + 2", "(120+30)*2", "sqrt(144)", "sin(30)", "2^10", "1/3", "2×π", "1e-3 + .5", "-2^2", "2/-3"] {
            assert!(looks_like_math(text), "{text}");
        }
        for text in ["", "42", "1Password", "7zip", "Firefox", "Visual Studio Code", "1.2.3", "2026-12-10", "/tmp/2", "1e-3", "2+", "sqrt(", "sin", "2 2", "2(3)", "3+foo", "2+2)", "(2+2", "2+()"] {
            assert!(!looks_like_math(text), "{text}");
        }
    }

    #[test]
    fn index_requires_current_approval_and_respects_saved_settings() {
        use std::{fs, os::unix::fs::PermissionsExt, time::{SystemTime, UNIX_EPOCH}};
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("oml-activation-{}-{nonce}", std::process::id()));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let paths = Paths { config: root.join("config"), state: root.join("state") };
        oml_config::private_directory(&paths.config).unwrap();
        let directory = paths.config.join("plugins/org.example.calc");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("peer"), "not executed").unwrap();
        fs::set_permissions(directory.join("peer"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(directory.join("plugin.ron"), r#"(id: "org.example.calc", name: "Fixture", version: "0.1.0", publisher: "Tests", description: "Static only", protocol: 1, executable: "peer", lifecycle: OnDemand, activation: [Explicit, Prefix("calc"), MathExpression], settings: [(id: "automatic", label: "Automatic", kind: Boolean, default: Boolean(true))])"#).unwrap();
        let package = Package::load(&paths.config.join("plugins"), "org.example.calc").unwrap();
        assert!(ActivationIndex::load(&paths).unwrap().route("2+2").is_none());
        let mut approvals = Approvals::load(&paths).unwrap();
        approvals.enable(&paths, package.manifest()).unwrap();
        let approved = ActivationIndex::load(&paths).unwrap();
        assert!(approved.route("2+2").is_some());
        assert_eq!(approved.name("org.example.calc"), Some("Fixture"));
        let original = load_settings(&paths, package.manifest()).unwrap();
        let mut changed = original.clone();
        changed.insert("automatic".into(), Value::Boolean(false));
        oml_plugin_config::save_settings(&paths, package.manifest(), &original, &changed).unwrap();
        let index = ActivationIndex::load(&paths).unwrap();
        assert!(index.route("2+2").is_none());
        assert!(index.route("calc 2+2").is_some());
        assert!(!Trigger::MathExpression.allowed(package.manifest(), &changed));
        assert!(Trigger::Prefix("calc".into()).allowed(package.manifest(), &changed));
        assert!(!Trigger::Prefix("other".into()).allowed(package.manifest(), &changed));
        approvals.revoke(&paths, "org.example.calc").unwrap();
        assert!(ActivationIndex::load(&paths).unwrap().route("calc 2+2").is_none());
    }

    #[test]
    fn prefix_priority_opt_in_and_collisions() {
        let index = ActivationIndex(vec![entry("org.example.calc", "calc", true)]);
        let (value, trigger) = index.route("CALC 2+2").unwrap();
        assert_eq!(value.query, "2+2");
        assert_eq!(trigger, Trigger::Prefix("calc".into()));
        assert_eq!(index.route("2+2").unwrap().1, Trigger::MathExpression);
        assert!(index.route("@org.example.calc 2+2").is_none());
        assert!(index.route("calc").is_none());
        assert!(index.route("calc ").is_none());
        assert!(ActivationIndex::default().route("2+2").is_none());
        let disabled_math = ActivationIndex(vec![entry("org.example.calc", "calc", false)]);
        assert!(disabled_math.route("2+2").is_none());
        assert!(disabled_math.route("calc 2+2").is_some());
        let collision = ActivationIndex(vec![entry("org.example.calc", "calc", true), entry("org.example.other", "calc", true)]);
        assert!(collision.route("calc 2+2").is_none());
        assert!(collision.route("2+2").is_none());
    }
}
