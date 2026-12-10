//! Versioned, private usage data. Only the single-instance primary writes it.
use oml_core::UsageHistory;
use serde::{Deserialize, Serialize};
use oml_config::{Paths, decode, encode, read_private, write_atomic, write_new};
use std::{io, path::{Path, PathBuf}};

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
        let directory = Paths::for_user().ok().map(|paths| paths.state);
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
        let directory = self.directory()?;
        save(directory, &UsageHistory::default())?;
        // Explicit reset also removes the migration backup so history is not retained.
        match std::fs::remove_file(directory.join("usage.toml")) {
            Ok(()) => {},
            Err(e) if e.kind() == io::ErrorKind::NotFound => {},
            Err(e) => return Err(e),
        }
        self.writable = true;
        Ok(())
    }
}

fn load(directory: &Path) -> io::Result<UsageHistory> {
    let destination = directory.join("usage.ron");
    let stored: StoredHistory = match read_private(&destination) {
        Ok(content) => decode(&content)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let legacy = match read_private(&directory.join("usage.toml")) {
                Ok(content) => content,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(UsageHistory::default()),
                Err(error) => return Err(error),
            };
            let stored: StoredHistory = toml::from_str(&legacy).map_err(io::Error::other)?;
            validate(&stored)?;
            // Single primary writer. Never overwrite an existing RON file or the original TOML.
            write_new(&destination, &encode(&HistoryToSave { version: VERSION, history: &stored.history })?)?;
            stored
        }
        Err(error) => return Err(error),
    };
    validate(&stored)?;
    Ok(stored.history)
}

fn validate(stored: &StoredHistory) -> io::Result<()> {
    if stored.version != VERSION || !stored.history.validate() {
        return Err(io::Error::other("unsupported or invalid usage history"));
    }
    Ok(())
}

fn save(directory: &Path, history: &UsageHistory) -> io::Result<()> {
    if !history.validate() { return Err(io::Error::other("invalid usage history")); }
    write_atomic(&directory.join("usage.ron"), &encode(&HistoryToSave { version: VERSION, history })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oml_config::private_directory;
    use std::{fs::{self, OpenOptions}, io::Write, os::unix::fs::{OpenOptionsExt, PermissionsExt}, time::{SystemTime, UNIX_EPOCH}};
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
        assert_eq!(fs::metadata(temp.0.join("usage.ron")).unwrap().permissions().mode() & 0o777, 0o600);
        let mut store = HistoryStore { directory: Some(temp.0.clone()), writable: true };
        store.reset().unwrap();
        assert!(load(&temp.0).unwrap().is_empty());
    }

    #[test]
    fn migrates_legacy_once_and_reset_does_not_restore_it() {
        let temp = Temp::new();
        let mut history = UsageHistory::default();
        let app = Path::new("/Applications/Test.app");
        assert!(history.record(app, 100));
        let legacy = toml::to_string(&HistoryToSave { version: VERSION, history: &history }).unwrap();
        write_new(&temp.0.join("usage.toml"), &legacy).unwrap();
        assert_eq!(load(&temp.0).unwrap().score(app, 100), 15);
        assert_eq!(fs::read_to_string(temp.0.join("usage.toml")).unwrap(), legacy);
        let mut store = HistoryStore { directory: Some(temp.0.clone()), writable: true };
        store.reset().unwrap();
        assert!(!temp.0.join("usage.toml").exists());
        assert!(load(&temp.0).unwrap().is_empty());
    }

    #[test]
    fn corrupt_history_preserved_until_explicit_reset() {
        let temp = Temp::new();
        private_directory(&temp.0).unwrap();
        let path = temp.0.join("usage.ron");
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).unwrap();
        file.write_all(b"broken RON [").unwrap();
        drop(file);
        assert!(load(&temp.0).is_err());
        let mut store = HistoryStore { directory: Some(temp.0.clone()), writable: false };
        store.save(&UsageHistory::default()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken RON [");
        store.reset().unwrap();
        assert!(load(&temp.0).unwrap().is_empty());
    }
}
