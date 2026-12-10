//! Official source-only catalogue. All network/build work lives in Manager.
use crate::local_plugins;
use oml_config::Paths;
use oml_plugin_sdk::manifest::{Manifest, valid_id};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    os::unix::{fs::OpenOptionsExt, process::CommandExt},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const PLUGINS: &str = "https://github.com/melokki/onemorelauncher-plugins.git";
const CORE: &str = "https://github.com/melokki/onemorelauncher.git";
const MAX_LOG: u64 = 8 * 1024 * 1024;
const TAIL: u64 = 4096;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    schema_version: u32,
    kind: String,
    core_revision: String,
    plugins: Vec<Spec>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    id: String,
    version: String,
    protocol: u32,
    cargo_package: String,
    manifest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub manifest: Manifest,
    pub package: String,
    manifest_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Vec<u8>>,
}
#[derive(Debug)]
struct Checkout(PathBuf);
impl Drop for Checkout {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}
#[derive(Debug, Clone)]
pub struct Catalogue {
    checkout: Option<Arc<Checkout>>,
    pub fetched_at: u64,
    pub revision: String,
    pub core_revision: String,
    pub offers: Vec<Offer>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CachedCatalogue {
    revision: String,
    core_revision: String,
    fetched_at: u64,
    offers: Vec<Offer>,
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

pub fn newer(current: &str, offered: &str) -> bool {
    match (semver::Version::parse(current), semver::Version::parse(offered)) {
        (Ok(current), Ok(offered)) => offered.cmp_precedence(&current).is_gt(),
        _ => false,
    }
}

impl Catalogue {
    pub fn fresh(&self) -> bool { now().checked_sub(self.fetched_at).is_some_and(|age| age < 3600) }
    pub fn status_label(&self) -> String { catalogue_age_label(now().checked_sub(self.fetched_at)) }
}

// Evaluated on ordinary view redraws; no extra refresh or clock subscription.
fn catalogue_age_label(age: Option<u64>) -> String {
    match age {
        None => "Catalogue check time unavailable".into(),
        Some(0..=59) => "Catalogue checked just now".into(),
        Some(age @ 60..=3599) => {
            let minutes = age / 60;
            format!("Catalogue checked {minutes} minute{} ago", if minutes == 1 { "" } else { "s" })
        }
        Some(age) => {
            let hours = age / 3600;
            format!("Cached catalogue · checked {hours} hour{} ago", if hours == 1 { "" } else { "s" })
        }
    }
}

pub fn cached() -> io::Result<Catalogue> {
    let raw = oml_config::read_private(&cache_root()?.join("catalogue.ron"))?;
    decode_cached(&raw)
}

fn decode_cached(raw: &str) -> io::Result<Catalogue> {
    let mut cache: CachedCatalogue = oml_config::decode(raw)?;
    if !valid_revision(&cache.revision) || !valid_revision(&cache.core_revision) || cache.offers.len() > 128 {
        return Err(invalid("Invalid cached catalogue"));
    }
    let mut ids = HashSet::new();
    let mut icon_budget = 128 * 1024;
    for offer in &mut cache.offers {
        if let Some(bytes) = &offer.icon {
            if bytes.len() > icon_budget || crate::plugin_icon::decode(bytes).is_none() { offer.icon = None; }
            else { icon_budget -= bytes.len(); }
        }
        offer.manifest.validate().map_err(io::Error::other)?;
        if !ids.insert(&offer.manifest.id) || !valid_id(&offer.package) || offer.package.contains('.')
            || !offer.manifest_path.to_str().is_some_and(safe_relative) {
            return Err(invalid("Invalid cached offer"));
        }
    }
    Ok(Catalogue { checkout: None, revision: cache.revision, core_revision: cache.core_revision, fetched_at: cache.fetched_at, offers: cache.offers })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceRecord {
    repository: String,
    revision: String,
    core_revision: String,
    version: String,
    build_ms: u64,
    binary_bytes: u64,
}

pub type Cancel = Arc<AtomicBool>;
fn cancelled(cancel: &Cancel) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) { Err(io::Error::other("Operation cancelled")) } else { Ok(()) }
}
fn invalid(message: impl Into<String>) -> io::Error { io::Error::other(message.into()) }
fn valid_revision(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn safe_relative(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && value.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        && Path::new(value).components().all(|c| matches!(c, Component::Normal(_)))
}
fn regular_under(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut path = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else { return Err(invalid("Unsafe relative path")); };
        path.push(name);
        if fs::symlink_metadata(&path)?.file_type().is_symlink() { return Err(invalid("Symlinks are not supported in registry paths")); }
    }
    if !fs::symlink_metadata(&path)?.is_file() { return Err(invalid("Expected regular file")); }
    Ok(path)
}
fn read_registry(root: &Path) -> io::Result<(String, Vec<Offer>)> {
    let raw = oml_config::read_bounded(&regular_under(root, Path::new("registry/sources.json"))?)?;
    let registry: Registry = serde_json::from_str(&raw).map_err(io::Error::other)?;
    if registry.schema_version != 1 || registry.kind != "source-catalogue" || !valid_revision(&registry.core_revision) || registry.plugins.len() > 128 {
        return Err(invalid("Unsupported registry; expected source-catalogue v1 and a pinned core revision"));
    }
    let mut seen = HashSet::new();
    let mut offers = Vec::new();
    let mut icon_budget = 128 * 1024;
    for spec in registry.plugins {
        if !valid_id(&spec.id) || !seen.insert(spec.id.clone()) || !valid_id(&spec.cargo_package) || spec.cargo_package.contains('.')
            || !safe_relative(&spec.manifest) || !spec.manifest.starts_with("plugins/") || !spec.manifest.ends_with("/plugin.ron") {
            return Err(invalid("Invalid or duplicate catalogue entry"));
        }
        let manifest_path = PathBuf::from(spec.manifest);
        let manifest = Manifest::from_reader(File::open(regular_under(root, &manifest_path)?)?).map_err(io::Error::other)?;
        if manifest.id != spec.id || manifest.version != spec.version || manifest.protocol != spec.protocol {
            return Err(invalid("Registry and plugin manifest disagree"));
        }
        let icon = manifest_path.parent().and_then(|dir| regular_under(root, &dir.join(crate::plugin_icon::NAME)).ok())
            .and_then(|path| crate::plugin_icon::read(&path)).filter(|bytes| bytes.len() <= icon_budget);
        if let Some(bytes) = &icon { icon_budget -= bytes.len(); }
        offers.push(Offer { manifest, package: spec.cargo_package, manifest_path, icon });
    }
    Ok((registry.core_revision, offers))
}

fn cache_path() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    #[cfg(target_os = "macos")]
    let base = home.map(|p| p.join("Library/Caches"));
    #[cfg(not(target_os = "macos"))]
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| home.map(|p| p.join(".cache")));
    Ok(base.ok_or_else(|| invalid("No absolute cache directory"))?.join("one-more-launcher/marketplace"))
}
fn cache_root() -> io::Result<PathBuf> {
    let root = cache_path()?;
    oml_config::private_directory(root.parent().ok_or_else(|| invalid("Missing cache parent"))?)?;
    oml_config::private_directory(&root)?;
    Ok(root)
}
fn tool(name: &str) -> io::Result<Command> {
    // Finder and desktop menu launches may not inherit the interactive shell PATH.
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".local/bin"));
    }
    dirs.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    if let Some(path) = std::env::var_os("PATH") { dirs.extend(std::env::split_paths(&path).filter(|p| p.is_absolute())); }
    let executable = dirs.iter().map(|dir| dir.join(name)).find(|path| path.is_file()).ok_or_else(|| invalid(format!("{name} not found. Install Git and the Rust toolchain first.")))?;
    let mut cmd = Command::new(executable);
    cmd.env("PATH", std::env::join_paths(dirs).map_err(io::Error::other)?)
        .env("GIT_TERMINAL_PROMPT", "0").env("CARGO_TERM_COLOR", "never").stdin(Stdio::null());
    Ok(cmd)
}
fn tail(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL)))?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
fn stop(child: &mut Child) {
    // Child is launched in its own Unix process group. Cargo invokes rustc/linkers.
    // External kill avoids unsafe FFI in the workspace; direct-child kill is fallback.
    let _ = Command::new("/bin/kill").args(["-KILL", "--", &format!("-{}", child.id())]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
    let _ = child.wait();
}
fn run(cmd: &mut Command, phase: &str, log: &Path, limit: Duration, cancel: &Cancel, progress: &mut impl FnMut(String)) -> io::Result<String> {
    cancelled(cancel)?;
    progress(phase.into());
    let output = OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(log)?;
    let mut child = cmd.stdout(output.try_clone()?).stderr(output).process_group(0).spawn()?;
    let start = Instant::now();
    let mut last = start;
    loop {
        let failure = if cancelled(cancel).is_err() { Some("Operation cancelled") }
            else if start.elapsed() >= limit { Some("Command timed out") }
            else if fs::metadata(log).is_ok_and(|m| m.len() > MAX_LOG) { Some("Build output exceeded the limit") }
            else { None };
        if let Some(reason) = failure { stop(&mut child); return Err(invalid(format!("{phase}: {reason}"))); }
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = tail(log)?;
                progress(format!("{phase}\n{output}"));
                return if status.success() { Ok(output) } else { Err(invalid(format!("{phase} failed ({status})\n{output}"))) };
            }
            Ok(None) => {},
            Err(error) => { stop(&mut child); return Err(error); }
        }
        if last.elapsed() >= Duration::from_millis(500) {
            progress(format!("{phase}\n{}", tail(log).unwrap_or_default()));
            last = Instant::now();
        }
        thread::sleep(Duration::from_millis(75));
    }
}
fn git() -> io::Result<Command> {
    let mut cmd = tool("git")?;
    cmd.args(["-c", "core.hooksPath=/dev/null", "-c", "protocol.file.allow=never"]);
    Ok(cmd)
}
fn clone_repo(url: &str, dest: &Path, work: &Path, cancel: &Cancel, progress: &mut impl FnMut(String)) -> io::Result<()> {
    run(git()?.args(["clone", "--no-tags", "--single-branch", "--branch", "main", "--no-checkout", url]).arg(dest),
        "Fetching repository", &work.join("command.log"), Duration::from_secs(180), cancel, progress)?;
    Ok(())
}
fn checkout(root: &Path, revision: &str, work: &Path, cancel: &Cancel, progress: &mut impl FnMut(String)) -> io::Result<()> {
    if !valid_revision(revision) { return Err(invalid("Expected full Git commit ID")); }
    run(git()?.current_dir(root).args(["checkout", "--detach", revision]), "Checking out pinned source", &work.join("command.log"), Duration::from_secs(120), cancel, progress)?;
    let actual = revision_at(root, work, cancel, progress)?;
    if actual != revision { return Err(invalid("Git checkout revision mismatch")); }
    Ok(())
}
fn revision_at(root: &Path, work: &Path, cancel: &Cancel, progress: &mut impl FnMut(String)) -> io::Result<String> {
    let result = run(git()?.current_dir(root).args(["rev-parse", "--verify", "HEAD^{commit}"]), "Resolving Git commit", &work.join("command.log"), Duration::from_secs(15), cancel, progress)?;
    let revision = result.trim();
    if !valid_revision(revision) { return Err(invalid("Invalid Git revision")); }
    Ok(revision.into())
}
pub fn discover(cancel: &Cancel, mut progress: impl FnMut(String)) -> io::Result<Catalogue> {
    let root = cache_root()?;
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let work = root.join(format!("checkout-{}-{nonce}", std::process::id()));
    oml_config::private_directory(&work)?;
    let checkout_dir = Arc::new(Checkout(work));
    let source = checkout_dir.0.join("one-more-launcher-plugins");
    clone_repo(PLUGINS, &source, &checkout_dir.0, cancel, &mut progress)?;
    let revision = revision_at(&source, &checkout_dir.0, cancel, &mut progress)?;
    checkout(&source, &revision, &checkout_dir.0, cancel, &mut progress)?;
    let (core_revision, offers) = read_registry(&source)?;
    let fetched_at = now();
    let cache = CachedCatalogue { revision: revision.clone(), core_revision: core_revision.clone(), fetched_at, offers: offers.clone() };
    if let Err(error) = oml_config::encode(&cache).and_then(|raw| oml_config::write_atomic(&root.join("catalogue.ron"), &raw)) {
        eprintln!("Marketplace catalogue could not be cached: {error}");
    }
    Ok(Catalogue { checkout: Some(checkout_dir), revision, core_revision, fetched_at, offers })
}

pub fn build_install(catalogue: &Catalogue, id: &str, expected: Option<&Manifest>, enable: bool, cancel: &Cancel, mut progress: impl FnMut(String)) -> io::Result<String> {
    progress("Preparing source build…".into());
    let fetched;
    let catalogue = if catalogue.checkout.is_none() {
        fetched = discover(cancel, &mut progress)?;
        if fetched.revision != catalogue.revision || fetched.core_revision != catalogue.core_revision || fetched.offers != catalogue.offers {
            return Err(invalid("Catalogue changed; refresh and review again before building"));
        }
        &fetched
    } else { catalogue };
    let offer = catalogue.offers.iter().find(|offer| offer.manifest.id == id).ok_or_else(|| invalid("Unknown catalogue entry"))?;
    let paths = Paths::for_user()?;
    if let Some(old) = expected {
        if old.id != id || !newer(&old.version, &offer.manifest.version) { return Err(invalid("Update is not a newer version")); }
    } else if paths.config.join("plugins").join(id).exists() { return Err(invalid("Plugin already installed; refresh Installed")); }
    let mut cargo = tool("cargo")?;
    let work = &catalogue.checkout.as_ref().ok_or_else(|| invalid("Missing source checkout"))?.0;
    let source = work.join("one-more-launcher-plugins");
    let core = work.join("one-more-launcher");
    // A previous failed build may have left a partial SDK checkout. Re-fetch on retry.
    if core.exists() { fs::remove_dir_all(&core)?; }
    clone_repo(CORE, &core, work, cancel, &mut progress)?;
    checkout(&core, &catalogue.core_revision, work, cancel, &mut progress)?;
    let manifest = Manifest::from_reader(File::open(regular_under(&source, &offer.manifest_path)?)?).map_err(io::Error::other)?;
    if manifest != offer.manifest { return Err(invalid("Plugin manifest changed; refresh the catalogue")); }
    let source_icon = offer.manifest_path.parent().and_then(|dir| regular_under(&source, &dir.join(crate::plugin_icon::NAME)).ok())
        .and_then(|path| crate::plugin_icon::read(&path));
    if offer.icon.is_some() && offer.icon != source_icon { return Err(invalid("Plugin icon changed; refresh the catalogue")); }
    regular_under(&source, Path::new("Cargo.lock"))?;
    if revision_at(&source, work, cancel, &mut progress)? != catalogue.revision {
        return Err(invalid("Plugin source revision changed; refresh the catalogue"));
    }
    let changes = run(git()?.current_dir(&source).args(["status", "--porcelain", "--untracked-files=no"]),
        "Checking reviewed source", &work.join("command.log"), Duration::from_secs(30), cancel, &mut progress)?;
    if !changes.trim().is_empty() { return Err(invalid("Plugin source has tracked changes; refresh the catalogue")); }
    let target = cache_root()?.join("builds");
    oml_config::private_directory(&target)?;
    // A previous shared-cache binary must never be mistaken for this build's output.
    let release = target.join("release");
    match fs::symlink_metadata(&release) {
        Ok(meta) if !meta.is_dir() => return Err(invalid("Invalid build output directory")),
        Ok(_) => {},
        Err(error) if error.kind() == io::ErrorKind::NotFound => {},
        Err(error) => return Err(error),
    }
    let output = release.join(&manifest.executable);
    match fs::symlink_metadata(&output) {
        Ok(meta) if meta.is_file() => fs::remove_file(&output)?,
        Ok(_) => return Err(invalid("Invalid existing build output")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {},
        Err(error) => return Err(error),
    }
    let start = Instant::now();
    run(cargo.current_dir(&source).args(["build", "--release", "--locked", "-p", &offer.package, "--bin", &manifest.executable, "--target-dir"]).arg(&target),
        "Compiling selected plugin (release)", &work.join("command.log"), Duration::from_secs(900), cancel, &mut progress)?;
    cancelled(cancel)?;
    progress("Validating built package…".into());
    let staging = work.join("package");
    if staging.exists() { fs::remove_dir_all(&staging)?; }
    oml_config::private_directory(&staging)?;
    let binary = regular_under(&target, &Path::new("release").join(&manifest.executable))?;
    if fs::metadata(&binary)?.len() > 64 * 1024 * 1024 { return Err(invalid("Built executable exceeds the package size limit")); }
    fs::copy(binary, staging.join(&manifest.executable))?;
    fs::copy(regular_under(&source, &offer.manifest_path)?, staging.join("plugin.ron"))?;
    if let Some(bytes) = &source_icon { crate::plugin_icon::write(&staging.join(crate::plugin_icon::NAME),bytes)?; }
    let preview = local_plugins::inspect(&staging)?;
    if preview.manifest != offer.manifest { return Err(invalid("Built manifest does not match reviewed offer")); }
    cancelled(cancel)?;
    progress("Installing validated package…".into());
    let notice = if let Some(old) = expected {
        local_plugins::update_for_user(old, &preview).map_err(io::Error::other)?
    } else {
        let notice = local_plugins::install_for_user(&preview).map_err(io::Error::other)?;
        if enable {
            match local_plugins::change_for_user(&preview.manifest, local_plugins::Change::Enable) {
                Ok(_) => format!("{} installed and enabled.", manifest.name),
                Err(error) => format!("{notice} Automatic enable failed: {error}"),
            }
        } else { notice }
    };
    let elapsed = start.elapsed();
    let provenance = SourceRecord { repository: PLUGINS.into(), revision: catalogue.revision.clone(), core_revision: catalogue.core_revision.clone(), version: manifest.version, build_ms: elapsed.as_millis().min(u128::from(u64::MAX)) as u64, binary_bytes: preview.bytes };
    let recorded = oml_config::encode(&provenance).and_then(|content| oml_config::write_atomic(&paths.state.join("plugin-sources").join(format!("{id}.ron")), &content));
    Ok(format!("{notice} Build and staging: {:.2}s · {} bytes.{}", elapsed.as_secs_f64(), preview.bytes,
        if recorded.is_err() { " Source provenance could not be saved." } else { "" }))
}

pub fn clear_build_cache() -> Result<String, String> {
    let target = cache_root().map_err(|e| e.to_string())?.join("builds");
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(target).map_err(|e| e.to_string())?,
        Ok(_) => return Err("Build cache is not a regular directory".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.to_string()),
    }
    Ok("Marketplace build cache cleared. Installed plugins and Cargo's shared cache were not touched.".into())
}

#[cfg(feature = "dev-tools")]
pub fn developer_report() -> String {
    fn apparent_size(root: &Path) -> io::Result<u64> {
        let mut pending = vec![root.to_path_buf()];
        let mut count = 0usize;
        let mut bytes = 0u64;
        while let Some(path) = pending.pop() {
            count += 1;
            if count > 100_000 { return Err(invalid("Cache measurement exceeds 100,000 entries")); }
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(error) if path.as_path() == root && error.kind() == io::ErrorKind::NotFound => return Ok(0),
                Err(error) => return Err(error),
            };
            if meta.is_file() { bytes = bytes.saturating_add(meta.len()); }
            if meta.is_dir() {
                for entry in fs::read_dir(&path)? {
                    if pending.len() + count >= 100_000 { return Err(invalid("Cache measurement exceeds 100,000 entries")); }
                    pending.push(entry?.path());
                }
            }
        }
        Ok(bytes)
    }
    let mut report = String::from("Marketplace\n");
    let cache = cache_path().and_then(|root| apparent_size(&root.join("builds")));
    report.push_str(&format!("Build cache (apparent file bytes, not allocated disk): {}\n", cache.map_or_else(|e| format!("Unavailable ({e})"), |bytes| format!("{:.2} MiB", bytes as f64 / 1_048_576.0))));
    let paths = match Paths::for_user() { Ok(paths) => paths, Err(error) => return format!("{report}Installed plugins unavailable: {error}") };
    match oml_plugin_config::discover(&paths.config.join("plugins")) {
        Ok(entries) if entries.is_empty() => report.push_str("No installed plugins."),
        Ok(entries) => for (id, package) in entries {
            let Ok(package) = package else { continue; };
            let size = package.executable().and_then(fs::metadata).map(|meta| meta.len());
            report.push_str(&format!("{id}: {}\n", size.map_or_else(|e| format!("Unavailable ({e})"), |bytes| format!("{:.2} MiB executable", bytes as f64 / 1_048_576.0))));
            let record = oml_config::read_private(&paths.state.join("plugin-sources").join(format!("{id}.ron"))).and_then(|raw| oml_config::decode::<SourceRecord>(&raw));
            if let Ok(record) = record { report.push_str(&format!("  Last recorded source build (v{}): {:.2}s · {}\n", record.version, record.build_ms as f64 / 1000.0, record.revision)); }
        },
        Err(error) => report.push_str(&format!("Installed plugins unavailable: {error}")),
    }
    report
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalogue_age_uses_actual_elapsed_time() {
        assert_eq!(super::catalogue_age_label(Some(0)), "Catalogue checked just now");
        assert_eq!(super::catalogue_age_label(Some(60)), "Catalogue checked 1 minute ago");
        assert_eq!(super::catalogue_age_label(Some(120)), "Catalogue checked 2 minutes ago");
        assert_eq!(super::catalogue_age_label(Some(3600)), "Cached catalogue · checked 1 hour ago");
        assert_eq!(super::catalogue_age_label(None), "Catalogue check time unavailable");
    }
    use super::*;
    #[test]
    fn revisions_and_registry_paths_are_bounded() {
        assert!(valid_revision(&"a".repeat(40)));
        assert!(valid_revision(&"b".repeat(64)));
        assert!(!valid_revision("main"));
        assert!(!valid_revision(&"g".repeat(64)));
        assert!(safe_relative("plugins/calculator/plugin.ron"));
        for path in ["/tmp/plugin.ron", "../plugin.ron", "plugins/../plugin.ron", "plugins/./plugin.ron", "plugins//plugin.ron"] { assert!(!safe_relative(path)); }
    }
    #[test]
    fn registry_is_validated_against_static_manifest() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp = Checkout(std::env::temp_dir().join(format!("oml-registry-{}-{nonce}", std::process::id())));
        fs::create_dir_all(temp.0.join("registry")).unwrap();
        fs::create_dir_all(temp.0.join("plugins/test")).unwrap();
        let manifest = temp.0.join("plugins/test/plugin.ron");
        fs::write(&manifest, r#"(id: "org.example.test", name: "Fixture", version: "0.1.0", publisher: "Tests", description: "Static only", protocol: 1, executable: "peer", lifecycle: OnDemand, capabilities: [ClipboardWrite], activation: [Explicit])"#).unwrap();
        let path = temp.0.join("registry/sources.json");
        let mut registry = serde_json::json!({"schema_version": 1, "kind": "source-catalogue", "core_revision": "a".repeat(64), "plugins": [{"id": "org.example.test", "version": "0.1.0", "protocol": 1, "cargo_package": "peer", "manifest": "plugins/test/plugin.ron"}]});
        fs::write(&path, registry.to_string()).unwrap();
        let icon = crate::plugin_icon::test_png(16,16,255);
        fs::write(temp.0.join("plugins/test/icon.png"), &icon).unwrap();
        let (core_revision, offers) = read_registry(&temp.0).unwrap();
        assert_eq!(offers[0].icon.as_ref(),Some(&icon));
        assert_eq!(offers[0].manifest.id, "org.example.test");
        let cache = CachedCatalogue { revision: "a".repeat(64), core_revision, fetched_at: now(), offers };
        let decoded = decode_cached(&oml_config::encode(&cache).unwrap()).unwrap();
        assert!(decoded.checkout.is_none());
        assert!(decoded.fresh());
        assert_eq!(decoded.offers, cache.offers);
        assert!(decode_cached("broken").is_err());
        registry["plugins"][0]["version"] = serde_json::json!("0.2.0");
        fs::write(&path, registry.to_string()).unwrap();
        assert!(read_registry(&temp.0).is_err());
        registry["plugins"][0]["version"] = serde_json::json!("0.1.0");
        registry["plugins"][0]["manifest"] = serde_json::json!("plugins/../plugin.ron");
        fs::write(&path, registry.to_string()).unwrap();
        assert!(read_registry(&temp.0).is_err());
    }
    #[test]
    fn versions_are_compared_semantically() {
        assert!(newer("0.1.9", "0.1.10"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.2.0", "0.1.9"));
        assert!(newer("1.0.0-rc.1", "1.0.0"));
    }
    #[test]
    fn cancellation_is_checked_before_running_commands() {
        let cancel = Arc::new(AtomicBool::new(true));
        assert!(cancelled(&cancel).is_err());
    }
}
