//! Plugin search. Only one request is outstanding; the newest pending query
//! replaces intermediate edits. Explicit Session commands reuse their worker
//! until the view changes, is dismissed, or the connection fails.
use crate::{activation::Trigger, app::{Message, Notice}};
use iced::{Task, futures::channel::oneshot};
use oml_config::Paths;
use oml_plugin_config::approvals::Approvals;
use oml_platform::ipc::PluginActivation;
use oml_plugin_runtime::{Approval, Cancellation, Package, Session};
use oml_plugin_sdk::{
    manifest::{Capability, Lifecycle, Manifest, valid_id},
    presentation::{Filter, ListPresentation, QueryNavigation},
    protocol::{Invocation, InvocationContext, Outcome, Query, Request, RequestMessage, SearchResult, MAX_RESULTS},
    settings::Values,
};
use std::{collections::BTreeMap, os::unix::fs::MetadataExt, path::Path, sync::mpsc, thread::JoinHandle, time::{Duration, Instant}};

const LIMIT: u16 = 6;
const TIMEOUT: Duration = Duration::from_secs(2);

fn approval(paths: &Paths, package: &Package) -> Result<Approval, String> {
    let approvals = Approvals::load(paths).map_err(|error| error.to_string())?;
    let capabilities = approvals.capabilities(package.manifest()).ok_or("Plugin is not enabled for this version")?;
    Ok(Approval { enabled: true, capabilities })
}

pub fn validate_activation(value: &PluginActivation) -> Result<(), String> {
    if !valid_id(&value.plugin) { return Err("Invalid plugin ID".into()); }
    if value.command.as_ref().is_some_and(|id| !valid_id(id)) {
        return Err("Invalid plugin command ID".into());
    }
    if value.command.is_some() && value.mode.is_some() {
        return Err("A plugin command and explicit mode cannot be combined".into());
    }
    if value.cwd.as_ref().is_some_and(|cwd| !Path::new(cwd).is_absolute()) {
        return Err("Context directory must be absolute".into());
    }
    Request { id: 1, message: RequestMessage::Query(to_query(value)) }
        .validate().map_err(str::to_owned)
}

fn to_query(value: &PluginActivation) -> Query {
    let context = (value.cwd.is_some() || !value.arguments.is_empty()).then(|| InvocationContext {
        cwd: value.cwd.clone(), arguments: value.arguments.clone(),
    });
    Query { text: value.query.clone(), mode: value.mode.clone(), limit: LIMIT, context, settings: Default::default(), filters: Default::default() }
}

// A command is resolved on the worker, after package and approval checks.
// Do not accept a caller-supplied mode in place of its declared mode.
fn resolve_query(value: &PluginActivation, manifest: &Manifest, trigger: &Trigger) -> Result<Query, String> {
    let mut query = to_query(value);
    if let Some(id) = &value.command {
        if *trigger != Trigger::Explicit || manifest.id != value.plugin {
            return Err("Plugin commands require explicit activation".into());
        }
        let command = manifest.command(id).ok_or_else(|| format!("Plugin command {id} is no longer available"))?;
        query.mode = Some(command.mode.clone());
        query.limit = MAX_RESULTS;
    }
    Ok(query)
}

pub fn parse_query(text: &str) -> Option<PluginActivation> {
    let text = text.strip_prefix('@')?;
    // Require a separator: don't launch anything while the user is typing an ID.
    let (plugin, query) = text.split_once(' ')?;
    if !valid_id(plugin) { return None; }
    Some(PluginActivation { plugin: plugin.into(), command: None, mode: None, query: query.into(), cwd: None, arguments: Default::default() })
}

pub fn display_query(value: &PluginActivation) -> String {
    format!("@{} {}", value.plugin, value.query)
}

struct ActionRequest {
    invocation: Invocation,
    reply: oneshot::Sender<Result<Outcome, String>>,
}

struct QueryRequest {
    value: PluginActivation,
    filters: BTreeMap<String, String>,
    reply: oneshot::Sender<Result<PluginReply, String>>,
    #[cfg(feature = "dev-tools")]
    queued: std::time::Instant,
}

enum WorkerRequest {
    Query(QueryRequest),
    Invoke(ActionRequest),
    Stop,
}

#[derive(Debug, Clone)]
pub struct PluginReply {
    pub items: Vec<SearchResult>,
    pub list: Option<ListPresentation>,
    #[cfg(feature = "dev-tools")]
    pub timing: oml_platform::ipc::PluginQueryTiming,
    presentation: Presentation,
    query_id: u64,
    reusable: bool,
    actions: mpsc::SyncSender<WorkerRequest>,
}

#[derive(Debug, Clone)]
pub struct Presentation {
    pub name: String,
    pub icon: Option<iced::widget::image::Handle>,
    version: String,
}

// A foreground Session command may retain its process, but never its old
// result IDs. Context changes and different entry commands start fresh.
fn same_command(a: &PluginActivation, b: &PluginActivation) -> bool {
    a.command.is_some() && a.plugin == b.plugin && a.command == b.command
        && a.mode == b.mode && a.cwd == b.cwd && a.arguments == b.arguments
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ExecutableIdentity {
    device: u64, inode: u64, size: u64, modified: (i64, i64), changed: (i64, i64),
}

fn executable_identity(package: &Package) -> Result<ExecutableIdentity, String> {
    let path = package.executable().map_err(|error| error.to_string())?;
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    Ok(ExecutableIdentity { device: metadata.dev(), inode: metadata.ino(), size: metadata.size(),
        modified: (metadata.mtime(), metadata.mtime_nsec()), changed: (metadata.ctime(), metadata.ctime_nsec()) })
}

fn revalidate_lease(paths: &Paths, manifest: &Manifest, grant: &Approval, settings: &Values, identity: ExecutableIdentity) -> Result<(), String> {
    let package = Package::load(&paths.config.join("plugins"), &manifest.id).map_err(|error| error.to_string())?;
    if package.manifest() != manifest { return Err("Plugin manifest changed; reopen the command".into()); }
    if executable_identity(&package)? != identity { return Err("Plugin executable changed; reopen the command".into()); }
    if oml_plugin_config::load_settings(paths, package.manifest()).map_err(|error| error.to_string())? != *settings {
        return Err("Plugin settings changed; reopen the command".into());
    }
    let current = approval(paths, &package)?;
    if current.capabilities != grant.capabilities { return Err("Plugin grants changed; reopen the command".into()); }
    Ok(())
}

fn await_query(generation: u64, receive: oneshot::Receiver<Result<PluginReply, String>>) -> Task<Message> {
    Task::perform(async move { receive.await.unwrap_or_else(|_| Err("Plugin worker stopped".into())) }, move |result| Message::PluginResults(generation, result))
}

fn reuse_query(control: &mpsc::SyncSender<WorkerRequest>, value: PluginActivation, generation: u64, filters: BTreeMap<String, String>) -> Task<Message> {
    let (reply, receive) = oneshot::channel();
    if control.try_send(WorkerRequest::Query(QueryRequest { value, filters, reply,
        #[cfg(feature = "dev-tools")]
        queued: std::time::Instant::now(),
    })).is_err() {
        return Task::done(Message::PluginResults(generation, Err("Plugin session ended; edit the query to retry".into())));
    }
    await_query(generation, receive)
}

fn query_task(paths: Paths, value: PluginActivation, trigger: Trigger, generation: u64, cancel: Cancellation, cached: Option<Presentation>) -> (Task<Message>, Option<JoinHandle<()>>, mpsc::SyncSender<WorkerRequest>) {
    let (send, receive) = oneshot::channel();
    // Keep an independent stop handle even before the UI receives a reply.
    let (actions, inbox) = mpsc::sync_channel::<WorkerRequest>(1);
    let reply_actions = actions.clone();
    #[cfg(feature = "dev-tools")]
    let queued = std::time::Instant::now();
    let worker = std::thread::Builder::new().name("oml-plugin-query".into()).spawn(move || {
        #[cfg(feature = "dev-tools")]
        let mut timing = oml_platform::ipc::PluginQueryTiming { plugin: value.plugin.clone(), queue_ms: queued.elapsed().as_secs_f64() * 1000.0, ..Default::default() };
        #[cfg(feature = "dev-tools")]
        let started = std::time::Instant::now();
        let result: Result<_, String> = (|| {
            validate_activation(&value)?;
            #[cfg(feature = "dev-tools")]
            let phase = std::time::Instant::now();
            let package = Package::load(&paths.config.join("plugins"), &value.plugin).map_err(|error| error.to_string())?;
            #[cfg(feature = "dev-tools")]
            { timing.package_ms = phase.elapsed().as_secs_f64() * 1000.0; }
            #[cfg(feature = "dev-tools")]
            let phase = std::time::Instant::now();
            let approval = approval(&paths, &package)?;
            if to_query(&value).context.is_some() && !approval.capabilities.contains(&Capability::InvocationContext) {
                return Err("Plugin has no invocation context grant".into());
            }
            let settings = oml_plugin_config::load_settings(&paths, package.manifest()).map_err(|error| error.to_string())?;
            if !trigger.allowed(package.manifest(), &settings) { return Err("Plugin no longer allows this activation; reopen the launcher".into()); }
            let mut query = resolve_query(&value, package.manifest(), &trigger)?;
            query.settings = settings.clone();
            #[cfg(feature = "dev-tools")]
            { timing.authorization_ms = phase.elapsed().as_secs_f64() * 1000.0; }
            let identity = executable_identity(&package)?;
            let mut session = Session::start(&package, approval.clone(), TIMEOUT, &cancel).map_err(|error| error.to_string())?;
            if executable_identity(&package)? != identity { return Err("Plugin executable changed during startup; reopen the command".into()); }
            #[cfg(feature = "dev-tools")]
            {
                let (spawn, handshake) = session.startup_timings();
                timing.process_id = session.pid();
                timing.spawn_ms = spawn.as_secs_f64() * 1000.0;
                timing.handshake_ms = handshake.as_secs_f64() * 1000.0;
            }
            #[cfg(feature = "dev-tools")]
            let phase = std::time::Instant::now();
            let batch = session.query(query, &cancel).map_err(|error| error.to_string())?;
            #[cfg(feature = "dev-tools")]
            { timing.query_ms = phase.elapsed().as_secs_f64() * 1000.0; }
            #[cfg(feature = "dev-tools")]
            let phase = std::time::Instant::now();
            let manifest = package.manifest();
            let presentation = cached.filter(|value| value.version == manifest.version && value.name == manifest.name).unwrap_or_else(|| Presentation {
                name: manifest.name.clone(), version: manifest.version.clone(),
                icon: oml_platform::icons::plugin_artwork(package.directory()).map(|pixels| iced::widget::image::Handle::from_rgba(pixels.width, pixels.height, pixels.rgba)),
            });
            #[cfg(feature = "dev-tools")]
            { timing.artwork_ms = phase.elapsed().as_secs_f64() * 1000.0; }
            Ok((session, batch, manifest.clone(), approval, settings, presentation, identity))
        })();
        match result {
            Ok((mut session, batch, manifest, original_approval, settings, presentation, identity)) => {
                #[cfg(feature = "dev-tools")]
                { timing.worker_ms = started.elapsed().as_secs_f64() * 1000.0; }
                let reusable = manifest.lifecycle == Lifecycle::Session && value.command.is_some() && trigger == Trigger::Explicit;
                let has_items = !batch.items.is_empty();
                let reply = PluginReply { items: batch.items, list: batch.presentation, presentation: presentation.clone(), query_id: batch.query_id, reusable, actions: reply_actions.clone(),
                    #[cfg(feature = "dev-tools")]
                    timing,
                };
                if send.send(Ok(reply)).is_err() || (!reusable && !has_items) { return; }
                while !cancel.is_cancelled() {
                    let Ok(request) = inbox.recv() else { break; };
                    if cancel.is_cancelled() { break; }
                    match request {
                        WorkerRequest::Stop => break,
                        WorkerRequest::Invoke(action) => {
                            let result = revalidate_lease(&paths, &manifest, &original_approval, &settings, identity)
                                .and_then(|()| session.invoke(action.invocation, &cancel).map_err(|error| error.to_string()));
                            let failed = result.is_err();
                            if action.reply.send(result).is_err() || failed || !reusable { break; }
                        }
                        WorkerRequest::Query(request) => {
                            let QueryRequest { value: next, filters, reply,
                                #[cfg(feature = "dev-tools")]
                                queued,
                            } = request;
                            #[cfg(feature = "dev-tools")]
                            let started = std::time::Instant::now();
                            #[cfg(feature = "dev-tools")]
                            let mut timing = oml_platform::ipc::PluginQueryTiming { plugin: next.plugin.clone(), process_id: session.pid(), reused_session: true, queue_ms: queued.elapsed().as_secs_f64() * 1000.0, ..Default::default() };
                            let result = (|| {
                                if !reusable || !same_command(&value, &next) { return Err("Plugin session scope changed".into()); }
                                validate_activation(&next)?;
                                revalidate_lease(&paths, &manifest, &original_approval, &settings, identity)?;
                                let mut query = resolve_query(&next, &manifest, &trigger)?;
                                query.settings = settings.clone();
                                query.filters = filters;
                                #[cfg(feature = "dev-tools")]
                                { timing.authorization_ms = started.elapsed().as_secs_f64() * 1000.0; }
                                #[cfg(feature = "dev-tools")]
                                let phase = std::time::Instant::now();
                                let batch = session.query(query, &cancel).map_err(|error| error.to_string())?;
                                #[cfg(feature = "dev-tools")]
                                {
                                    timing.query_ms = phase.elapsed().as_secs_f64() * 1000.0;
                                    timing.worker_ms = started.elapsed().as_secs_f64() * 1000.0;
                                }
                                Ok(PluginReply { items: batch.items, list: batch.presentation, presentation: presentation.clone(), query_id: batch.query_id,
                                    reusable, actions: reply_actions.clone(),
                                    #[cfg(feature = "dev-tools")]
                                    timing,
                                })
                            })();
                            let failed = result.is_err();
                            if reply.send(result).is_err() || failed { break; }
                        }
                    }
                }
                // The worker owns and reaps the child, never the UI thread.
            }
            Err(error) => { let _ = send.send(Err(error)); }
        }
    });
    match worker {
        Ok(worker) => {
            (await_query(generation, receive), Some(worker), actions)
        }
        Err(error) => (Task::done(Message::PluginResults(generation, Err(error.to_string()))), None, actions),
    }
}

#[derive(Default)]
pub struct PluginSearch {
    pub active: Option<PluginActivation>,
    pub selected: usize,
    pub reply: Option<PluginReply>,
    pub presentation: Option<Presentation>,
    pub notice: Option<Notice>,
    pub busy: bool,
    pub rich_view: bool,
    pub grid_view: bool,
    pub grid_jump: Option<String>,
    recovery_wait: Option<(Instant, String)>,
    pub search_placeholder: Option<String>,
    // Layout-only metadata, never a source of actionable filter targets.
    pub header_filter: Option<Filter>,
    pub navigation: Option<QueryNavigation>,
    filters: BTreeMap<String, String>,
    restore_selection: Option<String>,
    generation: u64,
    pending: bool,
    trigger: Trigger,
    cancel: Cancellation,
    worker_control: Option<mpsc::SyncSender<WorkerRequest>>,
    reusable: bool,
    workers: Vec<JoinHandle<()>>,
}
impl PluginSearch {
    fn stop_worker(&mut self) {
        self.reusable = false;
        self.filters.clear();
        self.cancel.cancel();
        if let Some(control) = self.worker_control.take() {
            // Wake a worker waiting for an action even if its reply is still
            // queued in Iced. A full channel already has a request to wake it.
            let _ = control.try_send(WorkerRequest::Stop);
        }
    }
    pub fn clear(&mut self) {
        self.stop_worker();
        self.generation = self.generation.wrapping_add(1);
        self.active = None;
        self.reply = None;
        self.presentation = None;
        self.rich_view = false;
        self.grid_view = false;
        self.grid_jump = None;
        self.recovery_wait = None;
        self.search_placeholder = None;
        self.header_filter = None;
        self.navigation = None;
        self.pending = false;
        self.trigger = Trigger::Explicit;
        self.notice = None;
        self.selected = 0;
        self.restore_selection = None;
    }
    pub fn set(&mut self, value: PluginActivation, trigger: Trigger, paths: &Paths) -> Task<Message> {
        self.grid_jump = None;
        self.recovery_wait = None;
        let cached = if self.active.as_ref().is_some_and(|active| active.plugin == value.plugin) { self.presentation.take() } else { None };
        // Preserve only layout hints while a replacement query is pending.
        // Old result IDs and action leases must never survive a new query.
        let same_view = self.active.as_ref().is_some_and(|active|
            active.plugin == value.plugin && active.command == value.command && active.mode == value.mode
                && active.cwd == value.cwd && active.arguments == value.arguments);
        let rich_view = same_view && self.rich_view;
        let grid_view = same_view && self.grid_view;
        let placeholder = if same_view { self.search_placeholder.take() } else { None };
        let header_filter = if same_view { self.header_filter.take() } else { None };
        let was_nested = self.navigation.is_some();
        let navigation = self.navigation.take().filter(|navigation| same_view && navigation.matches_query(&value.query));
        if was_nested && navigation.is_none() { self.filters.clear(); }
        let keep_worker = trigger == Trigger::Explicit && self.trigger == Trigger::Explicit
            && self.active.as_ref().is_some_and(|active| same_command(active, &value))
            && self.worker_control.is_some() && (self.reusable || self.busy);
        if keep_worker {
            // Do not cancel a healthy Session connection just because another
            // edit arrived. Coalesce to the latest query, invalidate old leases.
            self.generation = self.generation.wrapping_add(1);
            self.reply = None;
            self.notice = None;
            self.selected = 0;
            self.restore_selection = None;
        } else {
            self.clear();
        }
        self.presentation = cached;
        self.rich_view = rich_view;
        self.grid_view = grid_view;
        self.search_placeholder = placeholder;
        self.header_filter = header_filter;
        self.navigation = navigation;
        self.active = Some(value);
        self.trigger = trigger;
        self.pending = true;
        self.pump(paths)
    }
    fn pump(&mut self, paths: &Paths) -> Task<Message> {
        if self.busy || !self.pending { return Task::none(); }
        let Some(value) = self.active.clone() else { return Task::none(); };
        self.pending = false;
        if self.reusable && let Some(control) = &self.worker_control {
            self.busy = true;
            return reuse_query(control, value, self.generation, self.filters.clone());
        }
        // A non-reusable worker may still be waiting for an action on a
        // superseded result. Wake it before replacing its handle.
        self.stop_worker();
        self.workers.retain(|worker| !worker.is_finished());
        // At most one querying/acting worker and one worker reaping an old
        // session. Never grow the worker count on rapid input.
        if self.workers.len() >= 2 {
            self.notice = Some(Notice::Error("Previous plugin is still stopping. Edit the query to retry.".into()));
            return Task::none();
        }
        self.busy = true;
        self.cancel = Cancellation::default();
        let (task, worker, control) = query_task(paths.clone(), value, self.trigger.clone(), self.generation, self.cancel.clone(), self.presentation.clone());
        self.workers.extend(worker);
        self.worker_control = Some(control);
        task
    }
    pub fn results(&mut self, generation: u64, result: Result<PluginReply, String>, paths: &Paths) -> Task<Message> {
        self.busy = false;
        // Only a worker whose control handle survived set()/clear() may be
        // reused. A stale reply from a different view cannot revive it.
        if self.worker_control.is_some() {
            self.reusable = result.as_ref().is_ok_and(|reply| reply.reusable);
            if result.is_err() || (generation != self.generation && !self.reusable) {
                self.stop_worker();
            }
        }
        if generation == self.generation && self.active.is_some() {
            match result {
                Ok(reply) => {
                    self.rich_view = reply.list.is_some();
                    self.grid_view = reply.list.as_ref().is_some_and(|list| list.grid.is_some());
                    self.search_placeholder = reply.list.as_ref().and_then(|list| list.search_placeholder.clone());
                    self.navigation = reply.list.as_ref().and_then(|list| list.navigation.clone()).filter(|nav|
                        self.active.as_ref().is_some_and(|active| active.command.is_some() && nav.matches_query(&active.query)));
                    self.header_filter = reply.list.as_ref().and_then(|list| {
                        (list.filters.len() == 1).then(|| list.filters[0].clone())
                    });
                    // Only send selections explicitly changed by the user. Older peers
                    // may describe filters but do not understand the new query field.
                    self.filters.retain(|id, option| reply.list.as_ref().is_some_and(|list|
                        list.filters.iter().any(|filter| &filter.id == id && &filter.selected == option)));
                    let preferred = self.restore_selection.take();
                    self.selected = preferred.as_deref().and_then(|id| reply.items.iter().position(|item| item.id == id))
                        .or_else(|| reply.list.as_ref().and_then(|list| list.preferred_result.as_deref())
                            .and_then(|id| reply.items.iter().position(|item| item.id == id))).unwrap_or(0);
                    if let Some(grid) = reply.list.as_ref().and_then(|list| list.grid.as_ref())
                        && ((preferred.is_none() && reply.list.as_ref().is_some_and(|list| list.preferred_result.is_none()))
                            || !grid.cells.iter().filter_map(|cell| cell.result_id.as_deref())
                                .any(|id| reply.items.get(self.selected).is_some_and(|item| item.id == id))) {
                        self.selected = grid.cells.iter().filter_map(|cell| cell.result_id.as_ref())
                            .find_map(|id| reply.items.iter().position(|item| &item.id == id)).unwrap_or(0);
                    }
                    self.presentation = Some(reply.presentation.clone());
                    self.reply = Some(reply);
                    // A grant, denial or other state transition ends the wait.
                    if self.recovery_wait.as_ref().is_some_and(|(_, action)|
                        self.grid_recovery_action().is_none_or(|(_, current)| current != action.as_str())) {
                        self.recovery_wait = None;
                    }
                },
                Err(error) => {
                    self.reply = None;
                    self.header_filter = None;
                    self.restore_selection = None;
                    self.recovery_wait = None;
                    self.notice = Some(Notice::Error(error));
                },
            }
        } else {
            // Release stale reply handles before scheduling the newest query.
            drop(result);
        }
        self.pump(paths)
    }
    pub fn visible_query<'a>(&self, query: &'a str) -> &'a str {
        self.navigation.as_ref().and_then(|nav| query.strip_prefix(&nav.prefix)).unwrap_or(query)
    }
    pub fn scoped_query(&self, text: String) -> String {
        if let Some(nav) = &self.navigation { format!("{}{text}", nav.prefix) } else { text }
    }
    pub fn filters_interactive(&self) -> bool { self.reusable && !self.busy && self.active.as_ref().is_some_and(|active| active.command.is_some()) }
    pub fn select_filter(&mut self, generation: u64, id: &str, option: &str, paths: &Paths) -> Task<Message> {
        if self.busy || !self.reusable || generation != self.generation { return Task::none(); }
        let Some(active) = self.active.clone().filter(|value| value.command.is_some()) else { return Task::none(); };
        let Some(filter) = self.reply.as_ref().and_then(|reply| reply.list.as_ref())
            .and_then(|list| list.filters.iter().find(|filter| filter.id == id)) else { return Task::none(); };
        if filter.selected == option || !filter.options.iter().any(|entry| entry.id == option) { return Task::none(); }
        self.filters.insert(id.to_owned(), option.to_owned());
        self.set(active, Trigger::Explicit, paths)
    }
    pub fn date_jump(&self) -> Option<oml_plugin_sdk::presentation::GridDateJump> {
        if self.busy || !self.grid_view || self.active.as_ref().is_none_or(|active| active.command.is_none()) { return None; }
        self.reply.as_ref()?.list.as_ref()?.grid.as_ref()?.date_jump
    }
    pub fn open_grid_jump(&mut self) -> bool {
        if self.grid_jump.is_some() || self.date_jump().is_none() { return false; }
        self.grid_jump = Some(String::new());
        true
    }
    pub fn grid_jump_query(&self, month: Option<u32>) -> Option<String> {
        let current = self.date_jump()?;
        let draft = self.grid_jump.as_deref()?;
        if let Some(month) = month { crate::grid_jump::month_query(draft, current, month) }
        else { crate::grid_jump::parse(draft) }
    }
    fn grid_recovery_action(&self) -> Option<(&str, &str)> {
        let reply = self.reply.as_ref()?;
        let id = reply.list.as_ref()?.grid.as_ref()?.recovery.as_ref()?.result_id.as_deref()?;
        let item = reply.items.iter().find(|item| item.id == id)?;
        Some((id, item.actions.first()?.id.as_str()))
    }

    pub fn recovery_waiting(&self) -> bool {
        self.recovery_wait.as_ref().is_some_and(|(until, _)| Instant::now() < *until)
    }

    pub fn start_grid_recovery(&mut self, generation: u64) -> Option<(Instant, Task<Message>)> {
        if self.busy || self.grid_jump.is_some() || !self.grid_view || generation != self.generation
            || self.recovery_waiting() || self.active.is_none() { return None; }
        let (id, action) = self.grid_recovery_action()?;
        let (id, action) = (id.to_owned(), action.to_owned());
        let until = Instant::now() + Duration::from_secs(120);
        self.recovery_wait = Some((until, action));
        // Unlike row activation, this must not select the recovery target.
        Some((until, self.invoke(Some((generation, id)))))
    }

    pub fn refresh_grid_recovery(&mut self, generation: u64, paths: &Paths) -> Task<Message> {
        if self.busy || self.grid_jump.is_some() || !self.grid_view || generation != self.generation
            || self.active.is_none() { return Task::none(); }
        let Some(reply) = &self.reply else { return Task::none(); };
        if reply.list.as_ref().and_then(|list| list.grid.as_ref()).and_then(|grid| grid.recovery.as_ref()).is_none() {
            return Task::none();
        }
        self.restore_selection = reply.items.get(self.selected).map(|item| item.id.clone());
        self.generation = self.generation.wrapping_add(1);
        self.pending = true;
        self.notice = None;
        self.pump(paths)
    }

    pub fn tick_grid_recovery(&mut self, until: Instant, paths: &Paths) -> Option<Task<Message>> {
        if self.recovery_wait.as_ref().is_none_or(|(token, _)| *token != until) { return None; }
        if Instant::now() >= until {
            self.recovery_wait = None;
            return None;
        }
        Some(self.refresh_grid_recovery(self.generation, paths))
    }

    pub fn stop_grid_recovery(&mut self, until: Instant) {
        if self.recovery_wait.as_ref().is_some_and(|(token, _)| *token == until) {
            self.recovery_wait = None;
        }
    }

    pub fn select_grid_cell(&mut self, generation: u64, id: &str) {
        if self.busy || self.grid_jump.is_some() || !self.grid_view || generation != self.generation { return; }
        let Some(reply) = &self.reply else { return; };
        let Some(grid) = reply.list.as_ref().and_then(|list| list.grid.as_ref()) else { return; };
        if grid.split_preview && grid.cells.iter().any(|cell| cell.result_id.as_deref() == Some(id))
            && let Some(index) = reply.items.iter().position(|item| item.id == id) {
            self.selected = index;
        }
    }
    pub fn move_grid_selection(&mut self, horizontal: bool, direction: i32) -> Option<String> {
        if self.busy || self.grid_jump.is_some() || !self.grid_view { return None; }
        let reply = self.reply.as_ref()?;
        let grid = reply.list.as_ref()?.grid.as_ref()?;
        let id = reply.items.get(self.selected)?.id.as_str();
        if let Some(next) = grid_neighbor(grid, id, horizontal, direction)
            && let Some(index) = reply.items.iter().position(|item| item.id == next) {
            self.selected = index;
            return None;
        }
        // Date grids explicitly opt into Gregorian queries through date_jump.
        if grid.columns != 7 || self.active.as_ref().is_none_or(|active| active.command.is_none()) { return None; }
        let cell = grid.cells.iter().find(|cell| cell.result_id.as_deref() == Some(id))?;
        crate::grid_jump::boundary_query(grid.date_jump?, &cell.label, horizontal, direction)
    }
    pub fn invoke_grid_control(&mut self, generation: u64, kind: oml_plugin_sdk::presentation::GridControlKind) -> Task<Message> {
        if self.busy || self.grid_jump.is_some() || generation != self.generation { return Task::none(); }
        let target = self.reply.as_ref().and_then(|reply| reply.list.as_ref()).and_then(|list| list.grid.as_ref())
            .and_then(|grid| grid.controls.iter().find(|control| control.kind == kind)).map(|control| control.result_id.clone());
        target.map_or_else(Task::none, |id| self.invoke(Some((generation, id))))
    }
    pub fn move_selection(&mut self, delta: i32) {
        if self.busy { return; }
        if self.retained_list() { self.notice = None; }
        let count = self.reply.as_ref().map_or(0, |reply| reply.items.len());
        if count > 0 {
            self.selected = self.selected.saturating_add_signed(delta as isize).min(count - 1);
        }
    }
    pub fn invoke(&mut self, row: Option<(u64, String)>) -> Task<Message> {
        self.invoke_action(row, None)
    }
    pub fn invoke_action(&mut self, row: Option<(u64, String)>, action_id: Option<&str>) -> Task<Message> {
        if self.grid_jump.is_some() || self.busy { return Task::none(); }
        let Some(reply) = &self.reply else { return Task::none(); };
        let item = match row {
            Some((generation, id)) if generation == self.generation => reply.items.iter().find(|item| item.id == id),
            Some(_) => None,
            None => reply.items.get(self.selected),
        };
        let Some(item) = item else { return Task::none(); };
        let action = match action_id { Some(id) => item.actions.iter().find(|action| action.id == id), None => item.actions.first() };
        let Some(action) = action else { return Task::none(); };
        let (send, receive) = oneshot::channel();
        let invocation = Invocation { query_id: reply.query_id, result_id: item.id.clone(), action_id: action.id.clone() };
        let generation = self.generation;
        self.busy = true;
        let sent = reply.actions.try_send(WorkerRequest::Invoke(ActionRequest { invocation, reply: send }));
        // Keep only a visual snapshot for a reusable rich list. The busy flag
        // blocks all invocations until a fresh query lease is installed.
        if !(reply.reusable && reply.list.as_ref().is_some_and(|list| list.status.is_none())) {
            self.reply = None;
        }
        self.notice = None;
        if sent.is_err() { return Task::done(Message::PluginInvoked(generation, Err("Plugin session ended".into()))); }
        Task::perform(async move { receive.await.unwrap_or_else(|_| Err("Plugin action worker stopped".into())) }, move |result| Message::PluginInvoked(generation, result))
    }
    pub fn action_finished(&mut self, generation: u64, succeeded: bool, refresh: bool, paths: &Paths) -> (bool, Task<Message>) {
        self.busy = false;
        let current = generation == self.generation && self.active.is_some();
        if !succeeded || !self.reusable {
            self.stop_worker();
            if current { self.reply = None; self.header_filter = None; self.recovery_wait = None; }
        }
        // A successful invocation consumes the old runtime lease. Refresh the
        // same foreground session before enabling any further actions.
        if current && succeeded && refresh && self.reusable && self.reply.is_some() {
            self.restore_selection = self.reply.as_ref().and_then(|reply| reply.items.get(self.selected)).map(|item| item.id.clone());
            self.generation = self.generation.wrapping_add(1);
            self.pending = true;
        }
        (current, self.pump(paths))
    }
    pub fn retained_list(&self) -> bool {
        self.reply.as_ref().is_some_and(|reply| reply.reusable && reply.list.as_ref().is_some_and(|list| list.status.is_none()))
    }
    pub fn dismiss_after_copy(&self) -> bool { self.trigger != Trigger::Explicit }
    pub fn generation(&self) -> u64 { self.generation }
    pub fn stop(&mut self) -> Vec<JoinHandle<()>> {
        self.clear();
        std::mem::take(&mut self.workers)
    }
}

// Position is a cell index, not an item index: decorative cells and header
// controls never receive keyboard selection.
fn grid_neighbor<'a>(grid: &'a oml_plugin_sdk::presentation::GridPresentation, id: &str, horizontal: bool, direction: i32) -> Option<&'a str> {
    let mut index = grid.cells.iter().position(|cell| cell.result_id.as_deref() == Some(id))?;
    let stride = if horizontal { 1 } else { isize::from(grid.columns) };
    let step = stride * direction.signum() as isize;
    if step == 0 { return None; }
    loop {
        index = index.checked_add_signed(step)?;
        let cell = grid.cells.get(index)?;
        if let Some(id) = &cell.result_id { return Some(id); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_navigation_skips_decorative_cells_and_never_selects_controls() {
        use oml_plugin_sdk::presentation::{GridCell, GridPresentation, Tone};
        let grid = GridPresentation { columns: 3, headings: Vec::new(), row_headings: Vec::new(), controls: Vec::new(), split_preview: false, date_jump: None, recovery: None,
            cells: [None, Some("a"), Some("b"), Some("c"), None, Some("d"), Some("e"), Some("f"), Some("g")]
                .into_iter().map(|id| GridCell { label: id.unwrap_or("").into(), result_id: id.map(str::to_owned),
                    tone: Tone::Normal, highlighted: false, markers: Vec::new(), preview: None }).collect() };
        assert_eq!(grid_neighbor(&grid, "a", true, -1), None);
        assert_eq!(grid_neighbor(&grid, "a", true, 1), Some("b"));
        assert_eq!(grid_neighbor(&grid, "b", true, 1), Some("c"));
        assert_eq!(grid_neighbor(&grid, "a", false, 1), Some("f"));
        assert_eq!(grid_neighbor(&grid, "d", false, -1), Some("b"));
        assert_eq!(grid_neighbor(&grid, "g", false, 1), None);
        assert_eq!(grid_neighbor(&grid, "control", true, 1), None);
    }

    #[test]
    fn split_grid_selection_is_local_and_generation_scoped() {
        use oml_plugin_sdk::presentation::{GridCell, GridPresentation, Tone};
        use oml_plugin_sdk::protocol::Action;
        let (control, inbox) = mpsc::sync_channel(1);
        let mut reply = empty_reply(&control, true);
        reply.items = ["first", "second", "next"].into_iter().map(|id| SearchResult {
            id: id.into(), title: id.into(), subtitle: None, preview: None,
            actions: vec![Action { id: "open".into(), label: "Open".into() }],
        }).collect();
        reply.list.as_mut().unwrap().grid = Some(GridPresentation {
            columns: 2, headings: Vec::new(), row_headings: Vec::new(), split_preview: true, date_jump: None, recovery: None, controls: vec![],
            cells: ["first", "second"].into_iter().map(|id| GridCell {
                label: id.into(), result_id: Some(id.into()), tone: Tone::Normal,
                highlighted: false, markers: Vec::new(), preview: None,
            }).collect(),
        });
        let mut state = PluginSearch { grid_view: true, generation: 7, reply: Some(reply), ..Default::default() };
        state.select_grid_cell(6, "second");
        assert_eq!(state.selected, 0);
        state.select_grid_cell(7, "next");
        assert_eq!(state.selected, 0);
        state.select_grid_cell(7, "second");
        assert_eq!(state.selected, 1);
        assert_eq!(state.move_grid_selection(true, -1), None);
        assert_eq!(state.selected, 0);
        assert!(inbox.try_recv().is_err());
        assert_eq!(state.generation(), 7);
        assert!(state.reply.is_some());
    }

    #[test]
    fn grid_recovery_invokes_only_the_current_target_and_restores_date() {
        use oml_plugin_sdk::presentation::{GridCell, GridPresentation, GridRecovery, Tone};
        use oml_plugin_sdk::protocol::{Action, SearchResult};
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut reply = empty_reply(&control, true);
        reply.items = [("first", "open"), ("second", "open"), ("access", "request-access")].into_iter().map(|(id, action)| SearchResult {
            id: id.into(), title: id.into(), subtitle: None, preview: None,
            actions: vec![Action { id: action.into(), label: action.into() }],
        }).collect();
        reply.list.as_mut().unwrap().grid = Some(GridPresentation {
            columns: 2, headings: Vec::new(), row_headings: Vec::new(), controls: Vec::new(), split_preview: true, date_jump: None,
            recovery: Some(GridRecovery { title: "Access required".into(), message: "Allow access".into(), result_id: Some("access".into()) }),
            cells: ["first", "second"].into_iter().map(|id| GridCell {
                label: id.into(), result_id: Some(id.into()), tone: Tone::Normal, highlighted: false, markers: Vec::new(), preview: None,
            }).collect(),
        });
        let mut state = PluginSearch { active: Some(command_activation()), reusable: true, grid_view: true,
            worker_control: Some(control.clone()), reply: Some(reply.clone()), selected: 1, generation: 7, ..Default::default() };
        assert!(state.start_grid_recovery(6).is_none());
        let (until, _) = state.start_grid_recovery(7).unwrap();
        assert!(state.recovery_waiting());
        let WorkerRequest::Invoke(action) = inbox.try_recv().unwrap() else { panic!("expected authorization action"); };
        assert_eq!(action.invocation.result_id, "access");
        assert_eq!(action.invocation.action_id, "request-access");
        assert_eq!(state.selected, 1);
        assert!(state.start_grid_recovery(7).is_none());
        let (current, _) = state.action_finished(7, true, true, &paths);
        assert!(current);
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Query(_))));
        let _ = state.results(state.generation(), Ok(reply.clone()), &paths);
        assert_eq!(state.selected, 1);
        assert!(state.recovery_waiting());
        assert!(state.tick_grid_recovery(until, &paths).is_some());
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Query(_))));
        reply.items.pop();
        reply.list.as_mut().unwrap().grid.as_mut().unwrap().recovery = None;
        let _ = state.results(state.generation(), Ok(reply), &paths);
        assert_eq!(state.selected, 1);
        assert!(!state.recovery_waiting());
        assert!(state.tick_grid_recovery(until, &paths).is_none());
        state.clear();
    }

    #[test]
    fn navigation_replaces_query_without_refreshing_consumed_lease_first() {
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let value = command_activation();
        let mut state = PluginSearch { active: Some(value.clone()), busy: true, reusable: true,
            worker_control: Some(control.clone()), reply: Some(empty_reply(&control, true)), ..Default::default() };
        let generation = state.generation();
        let (current, _) = state.action_finished(generation, true, false, &paths);
        assert!(current && !state.busy && state.reusable);
        assert!(inbox.try_recv().is_err());
        let mut next = value;
        next.query = "next".into();
        let _ = state.set(next.clone(), Trigger::Explicit, &paths);
        let WorkerRequest::Query(request) = inbox.try_recv().unwrap() else { panic!("expected replacement query"); };
        assert_eq!(request.value, next);
        assert_ne!(generation, state.generation());
        state.clear();
    }

    #[test]
    fn clearing_search_signals_worker_even_when_reply_sender_survives() {
        let (control, inbox) = mpsc::sync_channel(1);
        let _retained_reply_sender = control.clone();
        let mut search = PluginSearch { worker_control: Some(control), ..Default::default() };
        let cancel = search.cancel.clone();
        search.clear();
        assert!(cancel.is_cancelled());
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Stop)));
        assert!(search.worker_control.is_none());
    }

    fn command_activation() -> PluginActivation {
        let mut value = parse_query("@org.example.fixture ").unwrap();
        value.command = Some("agenda-preview".into());
        value
    }

    fn empty_reply(control: &mpsc::SyncSender<WorkerRequest>, reusable: bool) -> PluginReply {
        PluginReply { items: Vec::new(), list: Some(ListPresentation::default()),
            presentation: Presentation { name: "Fixture".into(), icon: None, version: "0.1.2".into() },
            query_id: 1, reusable, actions: control.clone(),
            #[cfg(feature = "dev-tools")]
            timing: Default::default(),
        }
    }

    #[test]
    fn date_jump_is_opt_in_and_submits_only_the_final_query() {
        use oml_plugin_sdk::presentation::{GridDateJump, GridPresentation};
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut reply = empty_reply(&control, true);
        reply.list.as_mut().unwrap().grid = Some(GridPresentation {
            columns: 1, headings: Vec::new(), row_headings: Vec::new(), cells: Vec::new(), controls: Vec::new(),
            split_preview: false, date_jump: None, recovery: None,
        });
        let mut value = command_activation();
        value.query = "2027-01-11".into();
        let mut state = PluginSearch { active: Some(value.clone()), grid_view: true,
            generation: 7, reply: Some(reply), reusable: true, worker_control: Some(control),
            trigger: Trigger::Explicit, ..Default::default() };
        assert!(!state.open_grid_jump());
        state.reply.as_mut().unwrap().list.as_mut().unwrap().grid.as_mut().unwrap().date_jump =
            Some(GridDateJump { year: 2027, month: 1 });
        assert!(state.open_grid_jump());
        state.grid_jump = Some("202x".into());
        assert_eq!(state.grid_jump_query(None), None);
        state.grid_jump = Some("2020".into());
        assert_eq!(state.grid_jump_query(Some(9)).as_deref(), Some("2020-09-01"));
        state.grid_jump = Some("aug 2028".into());
        assert!(!state.open_grid_jump());
        assert!(state.grid_jump.take().is_some());
        assert_eq!(state.active.as_ref().unwrap().query, "2027-01-11");
        assert!(state.open_grid_jump());
        state.grid_jump = Some("aug 2028".into());
        assert!(inbox.try_recv().is_err());
        value.query = state.grid_jump_query(None).unwrap();
        let _ = state.set(value.clone(), Trigger::Explicit, &paths);
        let WorkerRequest::Query(request) = inbox.try_recv().unwrap() else { panic!("expected direct query"); };
        assert_eq!(request.value, value);
        assert_eq!(request.value.query, "2028-08-01");
        assert!(state.grid_jump.is_none() && state.reply.is_none());
        assert_eq!(state.generation(), 8);
        assert!(inbox.try_recv().is_err());
    }

    #[test]
    fn session_edits_coalesce_even_during_initial_query_and_empty_results() {
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut value = command_activation();
        let mut state = PluginSearch { active: Some(value.clone()), busy: true,
            worker_control: Some(control.clone()), ..Default::default() };
        let original = state.generation();
        let cancel = state.cancel.clone();
        value.query = "sta".into();
        let _ = state.set(value.clone(), Trigger::Explicit, &paths);
        value.query = "stand-up".into();
        let _ = state.set(value.clone(), Trigger::Explicit, &paths);
        assert!(!cancel.is_cancelled());
        assert!(state.pending);
        assert!(inbox.try_recv().is_err());
        let _ = state.results(original, Ok(empty_reply(&control, true)), &paths);
        assert!(state.reusable && state.busy && !state.pending);
        assert!(state.reply.is_none());
        let WorkerRequest::Query(request) = inbox.try_recv().unwrap() else { panic!("expected latest query"); };
        assert_eq!(request.value, value);
        let _ = state.results(state.generation(), Ok(empty_reply(&control, true)), &paths);
        assert!(state.reusable && !state.busy);
        assert!(state.reply.as_ref().unwrap().items.is_empty());
        value.query.clear();
        let _ = state.set(value.clone(), Trigger::Explicit, &paths);
        let WorkerRequest::Query(request) = inbox.try_recv().unwrap() else { panic!("expected unfiltered query"); };
        assert_eq!(request.value, value);
        assert!(!cancel.is_cancelled());
        state.clear();
        assert!(cancel.is_cancelled());
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Stop)));
    }

    #[test]
    fn filter_selection_is_bound_to_current_session_and_valid_option() {
        use oml_plugin_sdk::presentation::{Filter, FilterOption};
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut reply = empty_reply(&control, true);
        reply.list.as_mut().unwrap().filters.push(Filter { id: "source".into(), label: "Source".into(), selected: "all".into(),
            options: vec![FilterOption { id: "all".into(), label: "All".into() }, FilterOption { id: "work".into(), label: "Work".into() }] });
        let mut state = PluginSearch { active: Some(command_activation()), reusable: true, reply: Some(reply),
            worker_control: Some(control.clone()), ..Default::default() };
        let generation = state.generation();
        let _ = state.select_filter(generation.wrapping_add(1), "source", "work", &paths);
        let _ = state.select_filter(generation, "source", "invalid", &paths);
        assert!(inbox.try_recv().is_err());
        let _ = state.select_filter(generation, "source", "work", &paths);
        let WorkerRequest::Query(request) = inbox.try_recv().unwrap() else { panic!("expected query"); };
        assert_eq!(request.filters.get("source").map(String::as_str), Some("work"));
        assert!(state.reply.is_none());
        state.clear();
        assert!(state.filters.is_empty());
    }

    #[test]
    fn changing_command_context_stops_worker_and_late_reply_cannot_revive_it() {
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut value = command_activation();
        let mut state = PluginSearch { active: Some(value.clone()), busy: true, reusable: true,
            worker_control: Some(control.clone()), ..Default::default() };
        let original = state.generation();
        let cancel = state.cancel.clone();
        value.cwd = Some("/tmp".into());
        let _ = state.set(value, Trigger::Explicit, &paths);
        assert!(cancel.is_cancelled());
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Stop)));
        assert!(!state.reusable);
        state.clear();
        let _ = state.results(original, Ok(empty_reply(&control, true)), &paths);
        assert!(!state.reusable && !state.busy);
        assert!(state.reply.is_none() && state.active.is_none());
    }

    #[test]
    fn changing_terminal_target_drops_previous_view_hints() {
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut value = command_activation();
        value.arguments.insert("terminal.pane".into(), "%1".into());
        let mut state = PluginSearch { active: Some(value.clone()), busy: true, reusable: true,
            worker_control: Some(control), rich_view: true, grid_view: true,
            search_placeholder: Some("Old pane".into()), ..Default::default() };
        let generation = state.generation();
        value.arguments.insert("terminal.pane".into(), "%2".into());
        let _ = state.set(value.clone(), Trigger::Explicit, &paths);
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Stop)));
        assert_ne!(state.generation(), generation);
        assert_eq!(state.active.as_ref(), Some(&value));
        assert!(!state.rich_view && !state.grid_view);
        assert!(state.search_placeholder.is_none() && state.reply.is_none());
        state.clear();
    }

    #[test]
    fn session_query_failure_releases_worker_and_result_lease() {
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut state = PluginSearch { active: Some(command_activation()), busy: true,
            reusable: true, worker_control: Some(control), ..Default::default() };
        let cancel = state.cancel.clone();
        let _ = state.results(state.generation(), Err("Plugin settings changed".into()), &paths);
        assert!(!state.reusable && !state.busy);
        assert!(state.reply.is_none() && state.worker_control.is_none());
        assert!(matches!(state.notice, Some(Notice::Error(_))));
        assert!(cancel.is_cancelled());
        assert!(matches!(inbox.try_recv(), Ok(WorkerRequest::Stop)));
    }

    #[test]
    fn session_scope_includes_command_and_invocation_context_not_search_text() {
        let a = command_activation();
        let mut b = a.clone();
        b.query = "filtered".into();
        assert!(same_command(&a, &b));
        b.arguments.insert("key".into(), "value".into());
        assert!(!same_command(&a, &b));
        b = a.clone();
        b.command = Some("schedule".into());
        assert!(!same_command(&a, &b));
        b = a.clone();
        b.command = None;
        assert!(!same_command(&b, &b));
    }

    #[test]
    fn successful_action_keeps_session_but_superseded_action_cannot_apply_effect() {
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut value = command_activation();
        let mut state = PluginSearch { active: Some(value.clone()), busy: true, reusable: true,
            worker_control: Some(control), ..Default::default() };
        let original = state.generation();
        value.query = "next".into();
        let _ = state.set(value.clone(), Trigger::Explicit, &paths);
        let (current, _) = state.action_finished(original, true, true, &paths);
        assert!(!current && state.reusable && state.busy);
        let WorkerRequest::Query(request) = inbox.try_recv().unwrap() else { panic!("expected latest query"); };
        assert_eq!(request.value, value);
        state.clear();
    }

    #[test]
    fn rich_action_refreshes_lease_and_preserves_selection() {
        use oml_plugin_sdk::protocol::{Action, SearchResult};
        let paths = Paths { config: Default::default(), state: Default::default() };
        let (control, inbox) = mpsc::sync_channel(1);
        let mut reply = empty_reply(&control, true);
        reply.items = ["first", "second"].into_iter().map(|id| SearchResult {
            id: id.into(), title: id.into(), subtitle: None, preview: None,
            actions: vec![Action { id: "copy".into(), label: "Copy".into() }],
        }).collect();
        reply.list.as_mut().unwrap().preferred_result = Some("first".into());
        let mut state = PluginSearch { active: Some(command_activation()), reusable: true,
            worker_control: Some(control.clone()), reply: Some(reply.clone()), selected: 1,
            ..Default::default() };
        let generation = state.generation();
        let _ = state.invoke(None);
        let WorkerRequest::Invoke(_) = inbox.try_recv().unwrap() else { panic!("expected action"); };
        assert!(state.busy && state.retained_list());
        let _ = state.invoke(None);
        assert!(inbox.try_recv().is_err());
        let (current, _) = state.action_finished(generation, true, true, &paths);
        assert!(current && state.busy && state.retained_list());
        assert_ne!(generation, state.generation());
        let WorkerRequest::Query(_) = inbox.try_recv().unwrap() else { panic!("expected fresh lease"); };
        reply.query_id = 2;
        let _ = state.results(state.generation(), Ok(reply), &paths);
        assert_eq!(state.selected, 1);
        assert!(!state.busy);
        assert_eq!(state.reply.as_ref().unwrap().query_id, 2);
        let _ = state.invoke(Some((generation, "first".into())));
        assert!(inbox.try_recv().is_err());
        state.clear();
    }

    #[test]
    fn replacement_query_retains_only_same_view_layout_hints() {
        let mut activation = parse_query("@org.example.fixture ").unwrap();
        activation.command = Some("agenda-preview".into());
        let mut state = PluginSearch { active: Some(activation.clone()), busy: true,
            rich_view: true, search_placeholder: Some("Filter events…".into()),
            header_filter: Some(Filter { id: "source".into(), label: "Source".into(), selected: "all".into(),
                options: vec![oml_plugin_sdk::presentation::FilterOption { id: "all".into(), label: "All sources".into() }] }),
            ..Default::default() };
        let paths = Paths { config: Default::default(), state: Default::default() };
        let generation = state.generation();
        activation.query = "stand-up".into();
        let _ = state.set(activation.clone(), Trigger::Explicit, &paths);
        assert!(state.rich_view);
        assert_eq!(state.search_placeholder.as_deref(), Some("Filter events…"));
        assert_eq!(state.header_filter.as_ref().unwrap().selected, "all");
        assert_ne!(generation, state.generation());
        assert!(state.reply.is_none());
        activation.command = Some("schedule".into());
        let _ = state.set(activation, Trigger::Explicit, &paths);
        assert!(!state.rich_view);
        assert!(state.search_placeholder.is_none());
        assert!(state.header_filter.is_none());
    }

    #[test]
    fn command_resolution_uses_current_manifest_and_existing_query_wire_shape() {
        let manifest = Manifest::from_reader(include_str!("../../../examples/plugin-fixture/plugin.ron").as_bytes()).unwrap();
        let mut activation = parse_query("@org.example.fixture ").unwrap();
        activation.command = Some("schedule".into());
        assert!(validate_activation(&activation).is_ok());
        let query = resolve_query(&activation, &manifest, &Trigger::Explicit).unwrap();
        assert_eq!(query.text, "");
        assert_eq!(query.limit, MAX_RESULTS);
        assert_eq!(query.mode.as_deref(), Some("schedule"));
        assert!(query.context.is_none());
        assert!(Request { id: 1, message: RequestMessage::Query(query) }.validate().is_ok());
        assert!(resolve_query(&activation, &manifest, &Trigger::MathExpression).is_err());
        let mut changed = manifest.clone();
        changed.commands.clear();
        assert!(resolve_query(&activation, &changed, &Trigger::Explicit).is_err());
        changed = manifest.clone();
        changed.commands[0].mode = "new-mode".into();
        assert_eq!(resolve_query(&activation, &changed, &Trigger::Explicit).unwrap().mode.as_deref(), Some("new-mode"));
        changed.id = "org.example.other".into();
        assert!(resolve_query(&activation, &changed, &Trigger::Explicit).is_err());
        activation.mode = Some("other".into());
        assert!(validate_activation(&activation).is_err());
    }

    #[test]
    fn explicit_only_and_no_context_by_default() {
        assert!(parse_query("Firefox").is_none());
        assert!(parse_query("@org.example").is_none());
        assert!(parse_query("@../bad text").is_none());
        let activation = parse_query("@org.example hello world").unwrap();
        assert_eq!(activation.query, "hello world");
        assert_eq!(to_query(&activation).limit, LIMIT);
        assert!(to_query(&activation).context.is_none());
        assert_eq!(display_query(&activation), "@org.example hello world");
    }
    #[test]
    fn rejects_invalid_context_and_mode() {
        let mut activation = parse_query("@org.example ").unwrap();
        activation.cwd = Some("relative".into());
        assert!(validate_activation(&activation).is_err());
        activation.cwd = Some("/tmp".into());
        activation.mode = Some("bad mode".into());
        assert!(validate_activation(&activation).is_err());
        activation.mode = Some("workspaces".into());
        assert!(validate_activation(&activation).is_ok());
    }
    #[test]
    fn missing_approval_and_version_mismatch_do_not_authorize() {
        use std::{fs, os::unix::fs::PermissionsExt, time::{SystemTime, UNIX_EPOCH}};
        let root = std::env::temp_dir().join(format!("oml-approval-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let paths = Paths { config: root.join("config"), state: root.join("state") };
        oml_config::private_directory(&paths.config).unwrap();
        let package_dir = paths.config.join("plugins/org.example.fixture");
        fs::create_dir_all(&package_dir).unwrap();
        fs::write(package_dir.join("peer"), "not executed").unwrap();
        fs::set_permissions(package_dir.join("peer"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(package_dir.join("plugin.ron"), r#"(id: "org.example.fixture", name: "Fixture", version: "0.1.0", publisher: "Tests", description: "Not executed", protocol: 1, executable: "peer", lifecycle: OnDemand, capabilities: [ClipboardWrite], activation: [Explicit])"#).unwrap();
        let package = Package::load(&paths.config.join("plugins"), "org.example.fixture").unwrap();
        assert!(approval(&paths, &package).is_err());
        let file = paths.config.join("plugin-approvals.ron");
        oml_config::write_atomic(&file, r#"(version: 1, plugins: [(id: "org.example.fixture", version: "0.0.1", capabilities: [])])"#).unwrap();
        assert!(approval(&paths, &package).is_err());
        oml_config::write_atomic(&file, r#"(version: 1, plugins: [(id: "org.example.fixture", version: "0.1.0", capabilities: [ClipboardWrite])])"#).unwrap();
        let grant = approval(&paths, &package).unwrap();
        assert!(grant.enabled);
        assert_eq!(grant.capabilities, vec![Capability::ClipboardWrite]);
        let settings = oml_plugin_config::load_settings(&paths, package.manifest()).unwrap();
        let identity = executable_identity(&package).unwrap();
        assert!(revalidate_lease(&paths, package.manifest(), &grant, &settings, identity).is_ok());
        fs::write(package_dir.join("new-peer"), "replacement").unwrap();
        fs::set_permissions(package_dir.join("new-peer"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(package_dir.join("new-peer"), package_dir.join("peer")).unwrap();
        assert!(revalidate_lease(&paths, package.manifest(), &grant, &settings, identity).is_err());
        let identity = executable_identity(&package).unwrap();
        oml_config::write_atomic(&file, r#"(version: 1, plugins: [])"#).unwrap();
        assert!(revalidate_lease(&paths, package.manifest(), &grant, &settings, identity).is_err());
    }
    #[test]
    fn stale_actions_and_clearing_invalidate_generation() {
        let mut state = PluginSearch::default();
        let before = state.generation();
        state.clear();
        assert_ne!(before, state.generation());
        assert!(state.cancel.is_cancelled());
        assert!(state.active.is_none());
    }
}

#[cfg(test)]
mod nested_navigation_tests {
    use super::*;

    #[test]
    fn editable_query_does_not_expose_or_overwrite_scope() {
        let state = PluginSearch { navigation: Some(QueryNavigation {
            prefix: "day:2026-12-11:".into(), back_query: "2026-12-11".into(),
        }), ..Default::default() };
        assert_eq!(state.visible_query("day:2026-12-11:meeting"), "meeting");
        assert_eq!(state.scoped_query("other".into()), "day:2026-12-11:other");
        assert_eq!(state.scoped_query(String::new()), "day:2026-12-11:");
    }
}
