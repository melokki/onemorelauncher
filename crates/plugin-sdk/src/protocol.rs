//! Version 1 JSON wire types. Runtime policy and scheduling belong to the host.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Nonzero request IDs are unique for the lifetime of a connection.
pub type RequestId = u64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: RequestId,
    pub message: RequestMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case", deny_unknown_fields)]
pub enum RequestMessage {
    Hello { protocol: u32 },
    Query(Query),
    Invoke(Invocation),
    Cancel { target: RequestId },
    Shutdown,
}

/// Opaque caller context is opt-in; it is not an authorization token.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InvocationContext {
    pub cwd: Option<String>,
    pub arguments: BTreeMap<String, String>,
}

impl InvocationContext {
    /// Protocol-level bounds; individual context conventions can require more.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.cwd.as_ref().is_some_and(|cwd| !bounded_text(cwd, 4096))
            || self.arguments.len() > 32
            || self.arguments.iter().any(|(key, value)| !crate::manifest::valid_id(key) || !bounded_text(value, 4096))
        {
            return Err("invalid invocation context");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub text: String,
    pub mode: Option<String>,
    pub limit: u16,
    pub context: Option<InvocationContext>,
    /// Effective non-secret settings; omitted for plugins without a schema.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: crate::settings::Values,
    /// View-local filter selections, separate from invocation context and settings.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub filters: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    /// ID of a previously returned query, preventing stale result selection.
    pub query_id: RequestId,
    pub result_id: String,
    pub action_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub id: RequestId,
    pub message: ResponseMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResponseMessage {
    Ready { protocol: u32, plugin_id: String },
    Results { items: Vec<SearchResult> },
    /// Optional rich list metadata; legacy peers continue returning Results.
    PresentedResults { items: Vec<SearchResult>, presentation: crate::presentation::ListPresentation },
    Invoked { outcome: Outcome },
    Ack,
    Error { code: ErrorCode, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchResult {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub preview: Option<String>,
    /// First action is the primary one. IDs are unique within this result.
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub label: String,
}

/// Requests for host-side effects. The host must authorize and validate each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Done,
    CopyText(String),
    OpenUrl(String),
    Navigate { mode: String, query: String },
    ReplaceQuery(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    UnsupportedProtocol,
    InvalidRequest,
    StaleResult,
    Cancelled,
    Internal,
}

pub const MAX_RESULTS: u16 = 64;
pub const MAX_ACTIONS: usize = 16;

fn bounded_text(text: &str, max: usize) -> bool {
    text.len() <= max && !text.contains('\0')
}

impl Request {
    /// Structural limits only. The runtime must also enforce connection state,
    /// request ID uniqueness, granted capabilities and current query ownership.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.id == 0 { return Err("zero request id"); }
        match &self.message {
            RequestMessage::Query(q) => {
                crate::settings::validate_wire(&q.settings).map_err(|_| "invalid query settings")?;
                if q.filters.len() > crate::presentation::MAX_FILTERS
                    || q.filters.iter().any(|(id, option)| !crate::manifest::valid_id(id) || !crate::manifest::valid_id(option))
                { return Err("invalid query filters"); }
                if q.limit == 0 || q.limit > MAX_RESULTS || !bounded_text(&q.text, 8192) {
                    return Err("invalid query text or limit");
                }
                if q.mode.as_ref().is_some_and(|mode| !crate::manifest::valid_id(mode)) {
                    return Err("invalid query mode");
                }
                if let Some(context) = &q.context {
                    context.validate()?;
                }
            }
            RequestMessage::Invoke(invocation) => {
                if invocation.query_id == 0 || !crate::manifest::valid_id(&invocation.result_id)
                    || !crate::manifest::valid_id(&invocation.action_id) {
                    return Err("invalid invocation");
                }
            }
            RequestMessage::Cancel { target } if *target == 0 || *target == self.id => {
                return Err("invalid cancellation target");
            }
            _ => {}
        }
        Ok(())
    }
}

/// Validates a result batch against the corresponding query's requested limit.
/// The host still needs to reject stale results and unauthorized actions.
pub fn validate_results(items: &[SearchResult], requested_limit: u16) -> Result<(), &'static str> {
    use std::collections::HashSet;
    if requested_limit == 0 || requested_limit > MAX_RESULTS || items.len() > usize::from(requested_limit) {
        return Err("result limit exceeded");
    }
    let mut ids = HashSet::new();
    for item in items {
        if !crate::manifest::valid_id(&item.id) || !ids.insert(&item.id) || item.title.trim().is_empty()
            || !bounded_text(&item.title, 512)
            || item.subtitle.as_ref().is_some_and(|s| !bounded_text(s, 1024))
            || item.preview.as_ref().is_some_and(|s| !bounded_text(s, 8192))
            || item.actions.is_empty() || item.actions.len() > MAX_ACTIONS {
            return Err("invalid search result");
        }
        let mut action_ids = HashSet::new();
        for action in &item.actions {
            if !crate::manifest::valid_id(&action.id) || !action_ids.insert(&action.id)
                || action.label.trim().is_empty() || !bounded_text(&action.label, 128) {
                return Err("invalid result action");
            }
        }
    }
    Ok(())
}
