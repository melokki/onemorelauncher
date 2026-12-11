//! Opt-in terminal targeting convention layered on protocol v1 arguments.
//! No terminal discovery, process execution or authorization is performed here.
use crate::protocol::InvocationContext;
use std::{collections::BTreeMap, path::Path};

const PREFIX: &str = "terminal.";
const BACKEND: &str = "terminal.backend";
const SOCKET: &str = "terminal.socket";
const SERVER_PID: &str = "terminal.server-pid";
const CLIENT: &str = "terminal.client";
const SESSION: &str = "terminal.session";
const WINDOW: &str = "terminal.window";
const PANE: &str = "terminal.pane";

/// A caller-supplied snapshot, not evidence that a terminal still exists.
/// Plugins must revalidate the server and target immediately before effects.
/// An absent client must never be replaced with an arbitrary attached client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxTarget {
    pub socket: String,
    pub server_pid: u32,
    pub client: Option<String>,
    pub session: String,
    pub window: String,
    pub pane: String,
    pub cwd: String,
}

fn path(value: &str) -> bool {
    value.len() <= 4096 && Path::new(value).is_absolute() && !value.chars().any(char::is_control)
}

fn tmux_id(value: &str, prefix: char) -> bool {
    value.strip_prefix(prefix).is_some_and(|id| {
        !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) && id.parse::<u32>().is_ok()
    })
}

impl TmuxTarget {
    /// Validate the shape only; this deliberately does not touch the filesystem.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !path(&self.socket) || !path(&self.cwd) {
            return Err("terminal socket and directory must be absolute paths without control characters");
        }
        if self.server_pid == 0 {
            return Err("invalid terminal server PID");
        }
        if self.client.as_ref().is_some_and(|client| {
            client.trim().is_empty() || client.len() > 4096 || client.chars().any(char::is_control)
        }) {
            return Err("invalid terminal client");
        }
        if !tmux_id(&self.session, '$') || !tmux_id(&self.window, '@') || !tmux_id(&self.pane, '%') {
            return Err("invalid terminal session, window or pane ID");
        }
        Ok(())
    }

    /// Encode using the existing context fields, without a new wire variant.
    pub fn to_invocation(&self) -> Result<InvocationContext, &'static str> {
        self.validate()?;
        let mut arguments = BTreeMap::from([
            (BACKEND.into(), "tmux".into()),
            (SOCKET.into(), self.socket.clone()),
            (SERVER_PID.into(), self.server_pid.to_string()),
            (SESSION.into(), self.session.clone()),
            (WINDOW.into(), self.window.clone()),
            (PANE.into(), self.pane.clone()),
        ]);
        if let Some(client) = &self.client {
            arguments.insert(CLIENT.into(), client.clone());
        }
        Ok(InvocationContext { cwd: Some(self.cwd.clone()), arguments })
    }

    /// None means no terminal target was supplied. Partial, unsupported or
    /// malformed terminal contexts are errors, never a request to guess a target.
    /// Other namespaces may coexist with the terminal arguments.
    pub fn from_invocation(context: Option<&InvocationContext>) -> Result<Option<Self>, &'static str> {
        let Some(context) = context else { return Ok(None); };
        let args = &context.arguments;
        if !args.keys().any(|key| key.starts_with(PREFIX)) {
            return Ok(None);
        }
        context.validate()?;
        if args.keys().any(|key| key.starts_with(PREFIX) && !matches!(key.as_str(), BACKEND | SOCKET | SERVER_PID | CLIENT | SESSION | WINDOW | PANE)) {
            return Err("unknown terminal context argument");
        }
        let required = |key: &str| args.get(key).ok_or("incomplete terminal context");
        if required(BACKEND)? != "tmux" {
            return Err("unsupported terminal backend");
        }
        let pid = required(SERVER_PID)?;
        if !pid.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("invalid terminal server PID");
        }
        let target = Self {
            socket: required(SOCKET)?.clone(),
            server_pid: pid.parse().map_err(|_| "invalid terminal server PID")?,
            client: args.get(CLIENT).cloned(),
            session: required(SESSION)?.clone(),
            window: required(WINDOW)?.clone(),
            pane: required(PANE)?.clone(),
            cwd: context.cwd.clone().ok_or("missing terminal working directory")?,
        };
        target.validate()?;
        Ok(Some(target))
    }
}
