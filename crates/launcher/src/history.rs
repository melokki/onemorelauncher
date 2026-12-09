//! Versioned, private usage data. Only the single-instance primary writes it.
use oml_core::UsageHistory;
use serde::{Deserialize, Serialize};
use std::{fs::{self, DirBuilder, File, OpenOptions}, io::{self, Read, Write}, os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredHistory {
    version: u32,
    history: UsageHistory,
}

#[derive(Serialize)]
struct HistoryToSave<'a> {
    version: u32,
    history: &'a UsageHistory,
}

pub struct HistoryStore {
    directory: Option<PathBuf>,
    writable: bool,
}

impl HistoryStore {
    pub fn open() -> (Self, UsageHistory) {
        let directory = state_directory();
        let mut store = Self { directory, writable: true };
        match store.directory().and_then(load) {
            Ok(history) => (store, history),
            Err(error) => {
                // Preserve malformed or unsupported files until explicit reset.
                eprintln!("Usage history unavailable: {error}. Using session-only history; reset-history enables a fresh store.");
                store.writable = false;
                (store, UsageHistory::default())
            }
        }
    }

    fn directory(&self) -> io::Result<&Path> {
        self.directory.as_deref().ok_or_else(|| io::Error::other("no absolute state directory available"))
    }

    pub fn save(&self, history: &UsageHistory) -> io::Result<()> {
        if !self.writable { return Ok(()); }
        save(self.directory()?, history)
    }

    /// Reset may intentionally replace a malformed or newer history file.
    pub fn reset(&mut self) -> io::Result<()> {
        save(self.directory()?, &UsageHistory::default())?;
        self.writable = true;
        Ok(())
    }
}

fn state_directory() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    #[cfg(target_os = "macos")]
    let base = home()?.join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|path| path.is_absolute())
        .or_else(|| home().map(|path| path.join(".local/state")))?;
    Some(base.join("one-more-launcher"))
}

fn private_directory(directory: &Path) -> io::Result<()> {
    if let Some(parent) = directory.parent() { fs::create_dir_all(parent)?; }
    match DirBuilder::new().mode(0o700).create(directory) {
        Ok(()) => {},
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "usage directory must be private (0700) and not a symlink"));
    }
    Ok(())
}

fn load(directory: &Path) -> io::Result<UsageHistory> {
    private_directory(directory)?;
    let path = directory.join("usage.toml");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(UsageHistory::default()),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 || metadata.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("usage file must be a private regular file within the size limit"));
    }
    let mut content = String::new();
    File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_string(&mut content)?;
    if content.len() as u64 > MAX_FILE_BYTES { return Err(io::Error::other("usage file exceeds size limit")); }
    let stored: StoredHistory = toml::from_str(&content).map_err(io::Error::other)?;
    if stored.version != VERSION || !stored.history.validate() {
        return Err(io::Error::other("unsupported or invalid usage history"));
    }
    Ok(stored.history)
}

fn save(directory: &Path, history: &UsageHistory) -> io::Result<()> {
    private_directory(directory)?;
    if !history.validate() { return Err(io::Error::other("invalid usage history")); }
    let content = toml::to_string(&HistoryToSave { version: VERSION, history }).map_err(io::Error::other)?;
    if content.len() as u64 > MAX_FILE_BYTES { return Err(io::Error::other("usage file exceeds size limit")); }
    let destination = directory.join("usage.toml");
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temporary = directory.join(format!(".usage-{}-{nonce}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &destination)
    })();
    if result.is_err() { let _ = fs::remove_file(&temporary); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            Self(std::env::temp_dir().join(format!("oml-history-{}-{nonce}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
        }
    }
    impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn round_trip_and_reset() {
        let temp = Temp::new();
        let mut history = load(&temp.0).unwrap();
        assert!(history.is_empty());
        let path = Path::new("/Applications/Some App.app");
        assert!(history.record(path, 100));
        save(&temp.0, &history).unwrap();
        assert_eq!(load(&temp.0).unwrap().score(path, 100), 15);
        assert_eq!(fs::metadata(temp.0.join("usage.toml")).unwrap().permissions().mode() & 0o777, 0o600);
        let mut store = HistoryStore { directory: Some(temp.0.clone()), writable: true };
        store.reset().unwrap();
        assert!(load(&temp.0).unwrap().is_empty());
    }

    #[test]
    fn corrupt_history_preserved_until_explicit_reset() {
        let temp = Temp::new();
        private_directory(&temp.0).unwrap();
        let path = temp.0.join("usage.toml");
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).unwrap();
        file.write_all(b"broken TOML [").unwrap();
        drop(file);
        assert!(load(&temp.0).is_err());
        let mut store = HistoryStore { directory: Some(temp.0.clone()), writable: false };
        store.save(&UsageHistory::default()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken TOML [");
        store.reset().unwrap();
        assert!(load(&temp.0).unwrap().is_empty());
    }
}
