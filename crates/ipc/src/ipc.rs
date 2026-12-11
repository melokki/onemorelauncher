//! One private Unix socket per user/runtime directory. The kernel releases the
//! file lock on process exit, including crashes. Never unlink the lock file.
use crate::Command;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);
const MAGIC: u8 = 0xA1; // Protocol v1. Reject unknown versions.
const ACCEPTED: u8 = 1;
const REJECTED: u8 = 0;
const UNKNOWN: u8 = 2;
const ACTIVATE_PLUGIN: u8 = 15;
#[cfg(feature = "dev-tools")]
const DEV_SNAPSHOT: u8 = 240;
#[cfg(feature = "dev-tools")]
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DeveloperSnapshot {
    pub pid: u32,
    pub applications: usize,
    pub discovery_ms: Option<f64>,
    pub discovery_worker_ms: Option<f64>,
    pub discovery_delivery_ms: Option<f64>,
    pub catalogue_index_ms: Option<f64>,
    pub desktop_init_ms: Option<f64>,
    pub first_open_ms: Option<f64>,
    pub last_open_ms: Option<f64>,
    pub first_focus_ms: Option<f64>,
    pub last_focus_ms: Option<f64>,
    pub window_opens: u64,
    pub window_focuses: u64,
    pub last_filter_ms: Option<f64>,
    pub icon_cache_entries: usize,
    pub last_icon_ms: Option<f64>,
    pub activation_index_ms: Option<f64>,
    pub first_plugin_query: Option<PluginQueryTiming>,
    pub last_plugin_query: Option<PluginQueryTiming>,
    pub plugin_queries: u64,
    pub plugin_failures: u64,
}
#[cfg(feature = "dev-tools")]
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PluginQueryTiming {
    pub plugin: String,
    #[serde(default)]
    pub process_id: Option<u32>,
    #[serde(default)]
    pub reused_session: bool,
    pub queue_ms: f64,
    pub package_ms: f64,
    pub authorization_ms: f64,
    pub spawn_ms: f64,
    pub handshake_ms: f64,
    pub query_ms: f64,
    pub artwork_ms: f64,
    pub worker_ms: f64,
    pub input_to_reply_ms: Option<f64>,
}
#[cfg(feature = "dev-tools")]
static DEVELOPER: std::sync::LazyLock<std::sync::Mutex<DeveloperSnapshot>> = std::sync::LazyLock::new(|| std::sync::Mutex::new(DeveloperSnapshot::default()));
#[cfg(feature = "dev-tools")]
pub fn record_developer_metrics(update: impl FnOnce(&mut DeveloperSnapshot)) {
    if let Ok(mut snapshot) = DEVELOPER.lock() { update(&mut snapshot); }
}
const MAX_ACTIVATION: usize = 32 * 1024;

/// Generic caller-provided context, not a permission grant.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginActivation {
    pub plugin: String,
    /// Host resolves the command against the current approved manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub mode: Option<String>,
    pub query: String,
    pub cwd: Option<String>,
    pub arguments: std::collections::BTreeMap<String, String>,
}

pub enum Incoming {
    Command(Command),
    Plugin(PluginActivation),
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply { Accepted, Rejected, Unknown }

impl From<bool> for Reply {
    fn from(accepted: bool) -> Self {
        if accepted { Self::Accepted } else { Self::Rejected }
    }
}


#[derive(Debug)]
pub struct Endpoint {
    directory: PathBuf,
    manager: bool,
}

pub enum Instance {
    Primary(Primary),
    Existing,
    Absent,
}

pub struct Primary {
    _lock: File,
    listener: UnixListener,
    socket: PathBuf,
}

impl Endpoint {
    pub fn for_user() -> io::Result<Self> {
        let home = || {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .ok_or_else(|| io::Error::other("HOME must be an absolute path"))
        };
        #[cfg(target_os = "macos")]
        let base = home()?.join("Library/Caches");
        #[cfg(not(target_os = "macos"))]
        let base = match std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        {
            Some(path) => path,
            None => home()?.join(".cache"),
        };
        Self::new(base.join("one-more-launcher"))
    }

    fn new(directory: PathBuf) -> io::Result<Self> {
        if let Some(parent) = directory.parent() {
            fs::create_dir_all(parent)?;
        }
        match DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let metadata = fs::symlink_metadata(&directory)?;
        if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} must be a private, non-symlink directory (0700)", directory.display()),
            ));
        }
        Ok(Self { directory, manager: false })
    }

    /// Use a distinct lock and socket in the existing private runtime directory.
    pub fn for_manager() -> io::Result<Self> {
        Ok(Self { manager: true, ..Self::for_user()? })
    }

    fn socket(&self) -> PathBuf {
        self.directory.join(if self.manager { "mgr.sock" } else { "oml.sock" })
    }

    /// Check the lock before binding or removing a stale socket. A client-only
    /// invocation never takes ownership of a listening socket.
    pub fn acquire(&self, allow_start: bool) -> io::Result<Instance> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.directory.join(if self.manager { "manager.lock" } else { "instance.lock" }))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(Instance::Existing),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        if !allow_start {
            return Ok(Instance::Absent);
        }
        let socket = self.socket();
        remove_socket(&socket)?;
        let listener = UnixListener::bind(&socket)?;
        Ok(Instance::Primary(Primary { _lock: lock, listener, socket }))
    }

    /// Idempotent shutdown request; absence is success. No process-name matching.
    pub fn quit_if_running(&self) -> io::Result<()> {
        if matches!(self.acquire(false)?, Instance::Absent) { return Ok(()); }
        match self.send(Command::Quit) {
            Ok(()) => Ok(()),
            Err(_) if matches!(self.acquire(false)?, Instance::Absent) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Wait for the process to release its instance lock (not just accept IPC).
    pub fn wait_stopped(&self, timeout: Duration) -> io::Result<()> {
        let started = Instant::now();
        loop {
            if matches!(self.acquire(false)?, Instance::Absent) { return Ok(()); }
            if started.elapsed() >= timeout { return Err(io::Error::other("Shutdown is still in progress")); }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Retry connection only during startup. Never resend a command after any
    /// bytes have been written: toggle must not be executed twice.
    pub fn send(&self, command: Command) -> io::Result<()> {
        match self.send_reply(command)? {
            Reply::Accepted => Ok(()),
            Reply::Unknown => Err(io::Error::other("daemon response timed out; configuration outcome unknown")),
            Reply::Rejected => Err(io::Error::other("daemon rejected command (busy, invalid configuration or incompatible protocol)")),
        }
    }

    /// Preserve explicit rejection separately from an ambiguous transport failure.
    pub fn send_reply(&self, command: Command) -> io::Result<Reply> {
        self.send_bytes(&[MAGIC, command as u8])
    }

    pub fn activate_plugin(&self, activation: &PluginActivation) -> io::Result<()> {
        if self.manager { return Err(io::Error::other("not a launcher endpoint")); }
        let payload = serde_json::to_vec(activation).map_err(io::Error::other)?;
        if payload.len() > MAX_ACTIVATION { return Err(io::Error::other("activation too large")); }
        let mut bytes = vec![MAGIC, ACTIVATE_PLUGIN];
        bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&payload);
        match self.send_bytes(&bytes)? {
            Reply::Accepted => Ok(()),
            _ => Err(io::Error::other("plugin activation not acknowledged")),
        }
    }

    #[cfg(feature = "dev-tools")]
    pub fn developer_snapshot(&self) -> io::Result<DeveloperSnapshot> {
        if self.manager { return Err(io::Error::other("not a launcher endpoint")); }
        let mut stream = UnixStream::connect(self.socket())?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.write_all(&[MAGIC, DEV_SNAPSHOT])?;
        let mut size = [0; 4];
        stream.read_exact(&mut size).map_err(|_| io::Error::other("Launcher is not a compatible developer build"))?;
        let size = u32::from_be_bytes(size) as usize;
        if size == 0 || size > 4096 { return Err(io::Error::other("invalid developer snapshot size")); }
        let mut payload = vec![0; size];
        stream.read_exact(&mut payload)?;
        let snapshot: DeveloperSnapshot = serde_json::from_slice(&payload).map_err(io::Error::other)?;
        if snapshot.pid == 0 { return Err(io::Error::other("invalid launcher PID")); }
        Ok(snapshot)
    }

    fn send_bytes(&self, bytes: &[u8]) -> io::Result<Reply> {
        let started = Instant::now();
        let mut stream = loop {
            match UnixStream::connect(self.socket()) {
                Ok(stream) => break stream,
                Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused)
                    && started.elapsed() < TIMEOUT => {
                        thread::sleep(Duration::from_millis(20));
                    }
                Err(error) => return Err(error),
            }
        };
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.write_all(bytes)?;
        let mut response = [0];
        stream.read_exact(&mut response).map_err(|error| {
            io::Error::new(error.kind(), format!("daemon did not acknowledge command; outcome unknown: {error}"))
        })?;
        match response[0] {
            ACCEPTED => Ok(Reply::Accepted),
            REJECTED => Ok(Reply::Rejected),
            UNKNOWN => Ok(Reply::Unknown),
            _ => Err(io::Error::other("invalid daemon response; outcome unknown")),
        }
    }
}

impl Primary {
    pub fn listener(&self) -> io::Result<UnixListener> {
        self.listener.try_clone()
    }
}

impl Drop for Primary {
    fn drop(&mut self) {
        // The lock is still held here. No new primary can bind until we return.
        let _ = remove_socket(&self.socket);
    }
}

fn remove_socket(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_socket() => fs::remove_file(path),
        Ok(_) => Err(io::Error::other(format!("refusing to remove non-socket {}", path.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// One blocking worker, no timers or polling while idle. Commands are bounded
/// and allowlisted, not shell input. The callback must finish within the client timeout. Reload waits for application validation.
pub fn serve(listener: UnixListener, mut dispatch: impl FnMut(Command) -> Reply) -> io::Result<()> {
    serve_requests(listener, |request| match request {
        Incoming::Command(command) => dispatch(command),
        Incoming::Plugin(_) => Reply::Rejected,
    })
}

pub fn serve_requests(listener: UnixListener, mut dispatch: impl FnMut(Incoming) -> Reply) -> io::Result<()> {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                // A disconnected or malformed client must not stop the daemon.
                let _ = handle_request(stream, &mut dispatch);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
fn handle(stream: UnixStream, dispatch: &mut impl FnMut(Command) -> Reply) -> io::Result<()> {
    handle_request(stream, &mut |request| match request {
        Incoming::Command(command) => dispatch(command),
        Incoming::Plugin(_) => Reply::Rejected,
    })
}

/// Bound the entire request read, including the header and length prefix.
fn read_until(stream: &mut UnixStream, mut buffer: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !buffer.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return Err(io::Error::new(io::ErrorKind::TimedOut, "IPC request deadline")); }
        stream.set_read_timeout(Some(remaining))?;
        match stream.read(buffer) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "IPC request truncated")),
            Ok(count) => buffer = &mut buffer[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn handle_request(mut stream: UnixStream, dispatch: &mut impl FnMut(Incoming) -> Reply) -> io::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut request = [0; 2];
    read_until(&mut stream, &mut request, deadline)?;
    #[cfg(feature = "dev-tools")]
    if request == [MAGIC, DEV_SNAPSHOT] {
        let mut snapshot = DEVELOPER.lock().map_err(|_| io::Error::other("developer snapshot unavailable"))?.clone();
        snapshot.pid = std::process::id();
        let payload = serde_json::to_vec(&snapshot).map_err(io::Error::other)?;
        stream.write_all(&(payload.len() as u32).to_be_bytes())?;
        return stream.write_all(&payload);
    }
    let reply = if request[0] == MAGIC {
        if request[1] == ACTIVATE_PLUGIN {
            let mut size = [0; 4];
            read_until(&mut stream, &mut size, deadline)?;
            let size = u32::from_be_bytes(size) as usize;
            if size > MAX_ACTIVATION || size == 0 { Reply::Rejected } else {
                let mut payload = vec![0; size];
                read_until(&mut stream, &mut payload, deadline)?;
                serde_json::from_slice(&payload).map_or(Reply::Rejected, |activation| dispatch(Incoming::Plugin(activation)))
            }
        } else {
            Command::from_wire(request[1]).map_or(Reply::Rejected, |command| dispatch(Incoming::Command(command)))
        }
    } else { Reply::Rejected };
    stream.write_all(&[match reply { Reply::Accepted => ACCEPTED, Reply::Rejected => REJECTED, Reply::Unknown => UNKNOWN }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            // Short path, including on macOS (Unix socket path limit).
            Self(std::env::temp_dir().join(format!("oml-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn lock_excludes_other_instances_and_recovers_stale_socket() {
        let temp = Temp::new();
        let endpoint = Endpoint::new(temp.0.clone()).unwrap();
        assert!(matches!(endpoint.acquire(false).unwrap(), Instance::Absent));
        let stale = UnixListener::bind(endpoint.socket()).unwrap();
        drop(stale);
        let Instance::Primary(primary) = endpoint.acquire(true).unwrap() else { panic!("expected primary") };
        assert!(matches!(endpoint.acquire(true).unwrap(), Instance::Existing));
        drop(primary);
        assert!(!endpoint.socket().exists());
        assert!(matches!(endpoint.acquire(false).unwrap(), Instance::Absent));
    }

    #[test]
    fn manager_and_launcher_can_hold_independent_locks() {
        let temp = Temp::new();
        let launcher = Endpoint::new(temp.0.clone()).unwrap();
        let manager = Endpoint { manager: true, ..Endpoint::new(temp.0.clone()).unwrap() };
        let Instance::Primary(_launcher) = launcher.acquire(true).unwrap() else { panic!("expected launcher") };
        let Instance::Primary(_manager) = manager.acquire(true).unwrap() else { panic!("expected manager") };
        assert_ne!(launcher.socket(), manager.socket());
        assert!(matches!(manager.acquire(true).unwrap(), Instance::Existing));
    }

    #[test]
    fn actual_client_receives_ack_and_dispatches_once() {
        let temp = Temp::new();
        let endpoint = Endpoint::new(temp.0.clone()).unwrap();
        let Instance::Primary(primary) = endpoint.acquire(true).unwrap() else { panic!("expected primary") };
        let listener = primary.listener().unwrap();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut observed = Vec::new();
            handle(stream, &mut |command| { observed.push(command); Reply::Accepted }).unwrap();
            observed
        });
        endpoint.send(Command::Toggle).unwrap();
        assert_eq!(worker.join().unwrap(), vec![Command::Toggle]);
    }

    #[test]
    fn quit_is_idempotent_and_waits_for_instance_release() {
        let temp = Temp::new();
        let endpoint = Endpoint::new(temp.0.clone()).unwrap();
        endpoint.quit_if_running().unwrap();
        let Instance::Primary(primary) = endpoint.acquire(true).unwrap() else { panic!("expected primary") };
        let listener = primary.listener().unwrap();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle(stream, &mut |command| { assert_eq!(command, Command::Quit); Reply::Accepted }).unwrap();
            drop(primary);
        });
        endpoint.quit_if_running().unwrap();
        endpoint.wait_stopped(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
        endpoint.quit_if_running().unwrap();
    }

    #[test]
    fn manager_quit_leaves_launcher_running() {
        let temp = Temp::new();
        let launcher = Endpoint::new(temp.0.clone()).unwrap();
        let manager = Endpoint { manager: true, ..Endpoint::new(temp.0.clone()).unwrap() };
        let Instance::Primary(launcher_primary) = launcher.acquire(true).unwrap() else { panic!("expected launcher") };
        let Instance::Primary(manager_primary) = manager.acquire(true).unwrap() else { panic!("expected manager") };
        let listener = manager_primary.listener().unwrap();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle(stream, &mut |command| { assert_eq!(command, Command::Quit); Reply::Accepted }).unwrap();
            drop(manager_primary);
        });
        manager.quit_if_running().unwrap();
        manager.wait_stopped(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
        assert!(matches!(launcher.acquire(false).unwrap(), Instance::Existing));
        assert!(matches!(manager.acquire(false).unwrap(), Instance::Absent));
        let listener = launcher_primary.listener().unwrap();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle(stream, &mut |command| { assert_eq!(command, Command::Status); Reply::Accepted }).unwrap();
            drop(launcher_primary);
        });
        launcher.send(Command::Status).unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn reload_reply_reflects_application_outcome() {
        for (reply, wire) in [(Reply::Accepted, ACCEPTED), (Reply::Rejected, REJECTED), (Reply::Unknown, UNKNOWN)] {
            let (mut client, server) = UnixStream::pair().unwrap();
            client.write_all(&[MAGIC, Command::ReloadConfig as u8]).unwrap();
            handle(server, &mut |command| { assert_eq!(command, Command::ReloadConfig); reply }).unwrap();
            let mut response = [0];
            client.read_exact(&mut response).unwrap();
            assert_eq!(response, [wire]);
        }
    }

    #[test]
    fn invalid_version_and_opcode_are_rejected() {
        for request in [[0, 3], [MAGIC, 255]] {
            let (mut client, server) = UnixStream::pair().unwrap();
            client.write_all(&request).unwrap();
            handle(server, &mut |_| panic!("invalid command dispatched")).unwrap();
            let mut response = [1];
            client.read_exact(&mut response).unwrap();
            assert_eq!(response, [REJECTED]);
        }
    }

    #[cfg(feature = "dev-tools")]
    #[test]
    fn developer_snapshot_round_trips() {
        let temp = Temp::new();
        let endpoint = Endpoint::new(temp.0.clone()).unwrap();
        let Instance::Primary(primary) = endpoint.acquire(true).unwrap() else { panic!("expected primary") };
        let listener = primary.listener().unwrap();
        record_developer_metrics(|snapshot| {
            snapshot.last_filter_ms = Some(0.125);
            snapshot.discovery_worker_ms = Some(12.5);
            snapshot.first_plugin_query = Some(PluginQueryTiming { plugin: "org.example.fixture".into(), handshake_ms: 2.5, ..Default::default() });
        });
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_request(stream, &mut |_| panic!("developer query must not dispatch a UI command")).unwrap();
        });
        let snapshot = endpoint.developer_snapshot().unwrap();
        assert_eq!(snapshot.pid, std::process::id());
        assert_eq!(snapshot.last_filter_ms, Some(0.125));
        assert_eq!(snapshot.discovery_worker_ms, Some(12.5));
        assert_eq!(snapshot.first_plugin_query.unwrap().handshake_ms, 2.5);
        worker.join().unwrap();
    }

    #[cfg(not(feature = "dev-tools"))]
    #[test]
    fn production_rejects_developer_opcode() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(&[MAGIC, 240]).unwrap();
        handle_request(server, &mut |_| panic!("developer query dispatched in production")).unwrap();
        let mut reply = [1];
        client.read_exact(&mut reply).unwrap();
        assert_eq!(reply, [REJECTED]);
    }

    #[test]
    fn named_activation_preserves_legacy_json_and_round_trips() {
        let old = r#"{"plugin":"org.example.fixture","mode":null,"query":"","cwd":null,"arguments":{}}"#;
        let mut activation: PluginActivation = serde_json::from_str(old).unwrap();
        assert!(activation.command.is_none());
        assert_eq!(serde_json::to_string(&activation).unwrap(), old);
        activation.command = Some("schedule".into());
        let encoded = serde_json::to_string(&activation).unwrap();
        assert_eq!(serde_json::from_str::<PluginActivation>(&encoded).unwrap(), activation);
    }

    #[test]
    fn contextual_activation_round_trips() {
        let temp = Temp::new();
        let endpoint = Endpoint::new(temp.0.clone()).unwrap();
        let Instance::Primary(primary) = endpoint.acquire(true).unwrap() else { panic!("expected primary") };
        let listener = primary.listener().unwrap();
        let activation = PluginActivation {
            plugin: "org.example.fixture".into(), command: None, mode: Some("workspaces".into()), query: "hello world".into(),
            cwd: Some("/tmp/My Project".into()), arguments: [
                ("pane".into(), "%12".into()),
                ("terminal.backend".into(), "tmux".into()),
                ("terminal.socket".into(), "/tmp/tmux-1000/default".into()),
                ("terminal.server-pid".into(), "1234".into()),
                ("terminal.session".into(), "$1".into()),
                ("terminal.window".into(), "@2".into()),
                ("terminal.pane".into(), "%12".into()),
                ("terminal.client".into(), "/dev/pts/2".into()),
            ].into(),
        };
        let expected = activation.clone();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_request(stream, &mut |request| {
                let Incoming::Plugin(value) = request else { panic!("expected activation") };
                assert_eq!(value, expected);
                Reply::Accepted
            }).unwrap();
        });
        endpoint.activate_plugin(&activation).unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn expired_request_deadline_does_not_consume_buffered_bytes() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(&[MAGIC]).unwrap();
        let mut byte = [0];
        assert_eq!(read_until(&mut server, &mut byte, Instant::now()).unwrap_err().kind(), io::ErrorKind::TimedOut);
        read_until(&mut server, &mut byte, Instant::now() + TIMEOUT).unwrap();
        assert_eq!(byte, [MAGIC]);
    }

    #[test]
    fn truncated_request_is_not_dispatched() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(&[MAGIC, ACTIVATE_PLUGIN, 0, 0, 0, 5, b'{']).unwrap();
        drop(client);
        assert_eq!(handle_request(server, &mut |_| panic!("truncated request dispatched")).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn rejects_oversized_activation_before_reading_payload() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(&[MAGIC, ACTIVATE_PLUGIN]).unwrap();
        client.write_all(&((MAX_ACTIVATION + 1) as u32).to_be_bytes()).unwrap();
        handle_request(server, &mut |_| panic!("oversized request dispatched")).unwrap();
        let mut reply = [1];
        client.read_exact(&mut reply).unwrap();
        assert_eq!(reply, [REJECTED]);
    }

    #[test]
    fn does_not_remove_non_socket() {
        let temp = Temp::new();
        let endpoint = Endpoint::new(temp.0.clone()).unwrap();
        fs::write(endpoint.socket(), "keep me").unwrap();
        assert!(endpoint.acquire(true).is_err());
        assert_eq!(fs::read_to_string(endpoint.socket()).unwrap(), "keep me");
    }
}
