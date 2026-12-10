//! Native process runtime. Calls are blocking and belong on a bounded worker,
//! never the desktop event loop. No discovery or execution happens implicitly.
mod transport;

use oml_plugin_sdk::{
    PROTOCOL_VERSION,
    framing::{read_frame, write_frame},
    manifest::{Capability, Lifecycle, Manifest, valid_id},
    protocol::{Invocation, Outcome, Query, Request, RequestMessage, Response, ResponseMessage, SearchResult, validate_results},
};
use std::{
    fs::{self, File}, io::{self, BufReader}, os::unix::{fs::PermissionsExt, net::UnixStream},
    os::fd::OwnedFd, path::{Path, PathBuf}, process::{Child, Command, Stdio},
    sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant},
};
use transport::DeadlineIo;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
fn denied(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

/// Static package inspection; never starts an executable. Package directories
/// are named after manifest IDs. The caller must supply a trusted local root.
#[derive(Debug, Clone)]
pub struct Package {
    directory: PathBuf,
    manifest: Manifest,
}
impl Package {
    pub fn load(root: &Path, id: &str) -> io::Result<Self> {
        if !valid_id(id) { return Err(invalid("invalid plugin ID")); }
        if !fs::symlink_metadata(root)?.is_dir() { return Err(invalid("invalid plugin root")); }
        let directory = root.join(id);
        if !fs::symlink_metadata(&directory)?.is_dir() { return Err(invalid("invalid plugin directory")); }
        let directory = directory.canonicalize()?;
        let path = directory.join("plugin.ron");
        if !fs::symlink_metadata(&path)?.is_file() { return Err(invalid("invalid plugin manifest file")); }
        let manifest = Manifest::from_reader(File::open(path)?).map_err(io::Error::other)?;
        if manifest.id != id { return Err(invalid("plugin directory and manifest ID differ")); }
        let package = Self { directory, manifest };
        package.executable()?;
        Ok(package)
    }
    pub fn manifest(&self) -> &Manifest { &self.manifest }
    fn executable(&self) -> io::Result<PathBuf> {
        let path = self.directory.join(&self.manifest.executable);
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
            return Err(invalid("plugin executable must be an executable regular file, not a symlink"));
        }
        Ok(path)
    }
}

pub type DiscoveryEntry = (String, io::Result<Package>);

/// Enumerate packages without launching them. Invalid entries are reported
/// independently. At most 256 directory entries are inspected per call.
pub fn discover(root: &Path) -> io::Result<Vec<DiscoveryEntry>> {
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => return Err(invalid("invalid plugin root")),
        Ok(_) => {}
    }
    let mut entries = Vec::new();
    for (index, entry) in fs::read_dir(root)?.enumerate() {
        if index >= 256 { return Err(invalid("plugin directory entry limit exceeded")); }
        let entry = entry?;
        let Ok(id) = entry.file_name().into_string() else { continue };
        if !valid_id(&id) { continue; }
        entries.push((id.clone(), Package::load(root, &id)));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// Host-owned authorization, not derived automatically from a manifest.
/// Grants apply to host-mediated effects only; this is NOT an OS sandbox.
#[derive(Debug, Clone, Default)]
pub struct Approval {
    pub enabled: bool,
    pub capabilities: Vec<Capability>,
}

#[derive(Debug, Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) { self.0.store(true, Ordering::Relaxed); }
    pub fn is_cancelled(&self) -> bool { self.0.load(Ordering::Relaxed) }
}

#[derive(Debug)]
pub struct ResultBatch {
    pub query_id: u64,
    pub items: Vec<SearchResult>,
}

/// One interaction connection. The owner must drop it on dismissal or when
/// switching plugins. No background lifecycle is supported in this batch.
pub struct Session {
    child: Option<Child>,
    io: BufReader<DeadlineIo>,
    manifest: Manifest,
    approval: Approval,
    next_id: u64,
    current: Option<(u64, Vec<SearchResult>)>,
    timeout: Duration,
}
impl Session {
    pub fn start(package: &Package, approval: Approval, timeout: Duration, cancel: &Cancellation) -> io::Result<Self> {
        if !approval.enabled { return Err(denied("plugin is disabled")); }
        if package.manifest.lifecycle == Lifecycle::Background { return Err(denied("background plugins are not supported yet")); }
        if approval.capabilities.iter().any(|cap| !package.manifest.capabilities.contains(cap)) {
            return Err(denied("grant was not declared in manifest"));
        }
        if timeout < Duration::from_millis(1) || timeout > Duration::from_secs(30) {
            return Err(invalid("timeout must be between 1 ms and 30 s"));
        }
        if cancel.is_cancelled() { return Err(io::Error::other("plugin request cancelled")); }
        let (host, peer) = UnixStream::pair()?;
        let input = Stdio::from(OwnedFd::from(peer.try_clone()?));
        let output = Stdio::from(OwnedFd::from(peer));
        let child = Command::new(package.executable()?)
            .current_dir(&package.directory)
            .stdin(input).stdout(output).stderr(Stdio::null())
            .spawn()?;
        let mut session = Self {
            child: Some(child), io: BufReader::new(DeadlineIo::new(host)),
            manifest: package.manifest.clone(), approval, next_id: 1, current: None, timeout,
        };
        match session.exchange(RequestMessage::Hello { protocol: PROTOCOL_VERSION }, cancel)? {
            (_, ResponseMessage::Ready { protocol, plugin_id }) if protocol == PROTOCOL_VERSION && plugin_id == session.manifest.id => Ok(session),
            _ => Err(invalid("invalid plugin handshake")),
        }
    }

    pub fn pid(&self) -> Option<u32> { self.child.as_ref().map(Child::id) }

    pub fn query(&mut self, query: Query, cancel: &Cancellation) -> io::Result<ResultBatch> {
        self.current = None;
        if query.context.is_some() && !self.allowed(Capability::InvocationContext) {
            return Err(denied("plugin has no invocation context grant"));
        }
        let limit = query.limit;
        let (id, message) = self.exchange(RequestMessage::Query(query), cancel)?;
        let ResponseMessage::Results { items } = message else { return self.fail(invalid("expected query results")); };
        if let Err(error) = validate_results(&items, limit) { return self.fail(invalid(error)); }
        self.current = Some((id, items.clone()));
        Ok(ResultBatch { query_id: id, items })
    }

    /// Only the latest successful query may be invoked. Effects are returned,
    /// never executed; the desktop host must still validate destinations.
    pub fn invoke(&mut self, invocation: Invocation, cancel: &Cancellation) -> io::Result<Outcome> {
        if !self.current.as_ref().is_some_and(|(id, items)| *id == invocation.query_id && items.iter().any(|item| item.id == invocation.result_id && item.actions.iter().any(|action| action.id == invocation.action_id))) {
            return Err(invalid("stale or unknown plugin action"));
        }
        self.current = None;
        let (_, message) = self.exchange(RequestMessage::Invoke(invocation), cancel)?;
        let ResponseMessage::Invoked { outcome } = message else { return self.fail(invalid("expected invocation outcome")); };
        let permitted = match &outcome {
            Outcome::Done => true,
            Outcome::CopyText(text) => self.allowed(Capability::ClipboardWrite) && text.len() <= 65536 && !text.contains('\0'),
            Outcome::OpenUrl(url) => self.allowed(Capability::OpenUrl) && url.len() <= 8192 && !url.chars().any(char::is_control) && (url.starts_with("https://") || url.starts_with("http://")),
            Outcome::Navigate { mode, query } => valid_id(mode) && query.len() <= 8192 && !query.contains('\0'),
            Outcome::ReplaceQuery(query) => query.len() <= 8192 && !query.contains('\0'),
        };
        if !permitted { return self.fail(denied("invalid or unauthorized plugin outcome")); }
        Ok(outcome)
    }

    fn allowed(&self, capability: Capability) -> bool {
        self.manifest.capabilities.contains(&capability) && self.approval.capabilities.contains(&capability)
    }

    fn exchange(&mut self, message: RequestMessage, cancel: &Cancellation) -> io::Result<(u64, ResponseMessage)> {
        if self.child.is_none() { return Err(io::Error::other("plugin connection is closed")); }
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or_else(|| invalid("request ID exhausted"))?;
        let request = Request { id, message };
        request.validate().map_err(invalid)?;
        self.io.get_mut().begin(Instant::now() + self.timeout, cancel.clone());
        let result = (|| {
            write_frame(self.io.get_mut(), &request)?;
            let response = read_frame::<Response>(&mut self.io)?.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "plugin exited"))?;
            self.io.get_mut().remaining()?;
            if response.id != id { return Err(invalid("unexpected response ID")); }
            match response.message {
                ResponseMessage::Error { code, message } => Err(io::Error::other(format!("plugin error {code:?}: {message}"))),
                message => Ok((id, message)),
            }
        })();
        match result { Ok(value) => Ok(value), Err(error) => self.fail(error) }
    }

    pub fn shutdown(mut self) -> io::Result<()> {
        let result = self.exchange(RequestMessage::Shutdown, &Cancellation::default()).and_then(|(_, message)| {
            if message == ResponseMessage::Ack { Ok(()) } else { Err(invalid("expected shutdown acknowledgement")) }
        });
        self.stop();
        result
    }
    fn fail<T>(&mut self, error: io::Error) -> io::Result<T> { self.stop(); Err(error) }
    fn stop(&mut self) {
        self.current = None;
        self.io.get_mut().close();
        if let Some(mut child) = self.child.take()
            && !matches!(child.try_wait(), Ok(Some(_)))
        {
            // Reap the direct child. Descendant processes are not sandboxed.
            if child.kill().is_ok() { let _ = child.wait(); } else { let _ = child.try_wait(); }
        }
    }
}
impl Drop for Session { fn drop(&mut self) { self.stop(); } }
