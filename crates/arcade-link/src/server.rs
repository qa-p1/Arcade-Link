//! The resident side: listen on the endpoint and serve requests (SPEC §4).
//!
//! One accept thread blocks in `accept` (no timers, no polling); each
//! connection gets its own thread. Long work runs as a [`Job`] whose
//! progress and result are sent as notifications on the caller's connection.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use interprocess::local_socket::{prelude::*, Stream};
use serde_json::{json, Value};

use crate::endpoint::{self, EndpointInfo};
use crate::error::{reason, ErrorCode, LinkError};
use crate::manifest::{self, Action};
use crate::paths::{self, Locations};
use crate::transport;
use crate::wire::{self, method, InvokeRequest, InvokeResult, JobDone, JobProgress, LineReader, Message, PeerInfo};

/// How long a new connection may take to say `hello`.
const HELLO_TIMEOUT: Duration = Duration::from_secs(2);
/// How long to wait after a failed `accept`.
const ACCEPT_RETRY: Duration = Duration::from_millis(50);

/// What an app implements to serve the Link.
pub trait Handler: Send + Sync + 'static {
    /// Advertise only implemented optional methods. All callbacks execute on
    /// a connection worker; marshal UI work onto the app's UI thread.
    fn methods(&self) -> Vec<String> {
        Vec::new()
    }
    fn settings(&self) -> Result<(), LinkError> {
        Err(LinkError::unsupported_method(method::APP_SETTINGS))
    }
    /// Called after the response. Apps launch a successor that waits for the
    /// old process. Mode is "normal" (default) or "force".
    fn restart(&self, _mode: &str) -> Result<(), LinkError> {
        Err(LinkError::unsupported_method(method::APP_RESTART))
    }
    /// Validate app-specific busy state before acknowledging restart.
    fn restart_ready(&self, _mode: &str) -> Result<(), LinkError> {
        Ok(())
    }
    fn menu(&self) -> Result<Vec<manifest::MenuItem>, LinkError> {
        Err(LinkError::unsupported_method(method::APP_MENU))
    }
    fn menu_invoke(&self, _id: &str) -> Result<(), LinkError> {
        Err(LinkError::unsupported_method(method::APP_MENU_INVOKE))
    }
    fn shortcuts_set(&self, _id: &str, _accelerator: &str) -> Result<crate::app::ShortcutSetResult, LinkError> {
        Err(LinkError::unsupported_method(method::APP_SHORTCUTS_SET))
    }
    fn settings_export(&self) -> Result<Vec<crate::Content>, LinkError> {
        Err(LinkError::unsupported_method(method::APP_SETTINGS_EXPORT))
    }
    fn settings_import(&self, _inputs: &[crate::Content]) -> Result<crate::app::ImportResult, LinkError> {
        Err(LinkError::unsupported_method(method::APP_SETTINGS_IMPORT))
    }
    /// Link 1.4, a live search provider (SPEC §4.5): this app's rows for `query`, best first, within
    /// [`crate::search::PROVIDER_BUDGET`]. Advertise `search.query` in [`Handler::methods`] and declare
    /// `search` in the manifest. The server drops invalid items and keeps at most the query's limit.
    fn search_query(&self, _query: &crate::search::SearchQuery) -> Result<Vec<crate::search::SearchItem>, LinkError> {
        Err(LinkError::unsupported_method(method::SEARCH_QUERY))
    }
    /// Link 1.4: runs `request.action` on the item `request.item` (an id). Look the item up again and apply the
    /// same checks as the app's own UI; an unknown item or action is [`LinkError::not_found`].
    fn search_run(&self, _request: &crate::search::SearchRunRequest) -> Result<crate::search::SearchRunReply, LinkError> {
        Err(LinkError::unsupported_method(method::SEARCH_RUN))
    }
    /// The live action list (same shape as the manifest's `actions`).
    fn describe(&self) -> Vec<Action>;

    /// Runs an action: return a result directly, or start a job with
    /// [`InvokeContext::start_job`], move the [`Job`] to the worker that
    /// finishes it, and return its [`Job::ticket`].
    fn invoke(&self, request: InvokeRequest, ctx: &InvokeContext) -> Result<Reply, LinkError>;

    /// Extra fields for `app.status`.
    fn status(&self) -> Value {
        Value::Null
    }

    /// Brings the app's main window forward.
    fn activate(&self) -> Result<(), LinkError> {
        Err(LinkError::unavailable("this app has no window to show"))
    }

    /// Quits the app. Called after the `app.quit` response is sent.
    fn quit(&self) -> Result<(), LinkError> {
        Err(LinkError::unavailable("this app can't be quit over the Link"))
    }
}

/// An action's immediate answer.
pub enum Reply {
    Done(InvokeResult),
    Job(JobTicket),
}

/// Identifies a started job in [`Reply::Job`].
pub struct JobTicket {
    id: String,
    sink: Arc<dyn Sink>,
    gate: Arc<Gate>,
}

impl JobTicket {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn open(&self) {
        self.gate.open(&*self.sink);
    }
}

/// Where a job's messages go: a connection, or stdout in one-shot mode.
pub(crate) trait Sink: Send + Sync {
    /// Returns false once the receiver is gone.
    fn send(&self, m: &Message) -> bool;
    fn close(&self) {}
}

/// Job messages wait here until the `{"job": id}` response is on the wire,
/// so a fast job can never report before the caller knows its id.
struct Gate {
    queue: Mutex<Option<Vec<Message>>>,
}

impl Gate {
    fn closed() -> Arc<Gate> {
        Arc::new(Gate { queue: Mutex::new(Some(Vec::new())) })
    }

    fn send(&self, sink: &dyn Sink, m: Message) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        match q.as_mut() {
            Some(pending) => pending.push(m),
            None => {
                sink.send(&m);
            }
        }
    }

    fn open(&self, sink: &dyn Sink) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pending) = q.take() {
            for m in pending {
                sink.send(&m);
            }
        }
    }
}

type CancelHandler = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(crate) struct Jobs {
    next: AtomicU64,
    running: Mutex<HashMap<String, Arc<AtomicBool>>>,
    on_cancel: Mutex<HashMap<String, CancelHandler>>,
    idle: Condvar,
}

impl Jobs {
    fn count(&self) -> usize {
        self.running.lock().map(|m| m.len()).unwrap_or(0)
    }

    fn cancel(&self, id: &str) -> bool {
        match self.running.lock().ok().and_then(|m| m.get(id).cloned()) {
            Some(flag) => {
                flag.store(true, Ordering::SeqCst);
                let handler = self.on_cancel.lock().ok().and_then(|mut h| h.remove(id));
                if let Some(h) = handler {
                    h();
                }
                true
            }
            None => false,
        }
    }

    fn cancel_all(&self) {
        let ids: Vec<String> = self.running.lock().map(|m| m.keys().cloned().collect()).unwrap_or_default();
        for id in ids {
            self.cancel(&id);
        }
    }

    fn finish(&self, id: &str) {
        if let Ok(mut h) = self.on_cancel.lock() {
            h.remove(id);
        }
        if let Ok(mut m) = self.running.lock() {
            m.remove(id);
            if m.is_empty() {
                self.idle.notify_all();
            }
        }
    }
}

/// Passed to [`Handler::invoke`].
pub struct InvokeContext {
    pub(crate) sink: Arc<dyn Sink>,
    pub(crate) jobs: Arc<Jobs>,
    pub(crate) peer: PeerInfo,
    pub(crate) started: Mutex<Vec<String>>,
}

impl InvokeContext {
    /// The calling app (`arcade.lens`, …); empty in one-shot mode.
    pub fn peer(&self) -> &PeerInfo {
        &self.peer
    }

    /// Starts a job. Move it to wherever the work happens and call
    /// [`Job::finish`] when done.
    pub fn start_job(&self) -> Job {
        let n = self.jobs.next.fetch_add(1, Ordering::SeqCst) + 1;
        let id = format!("j-{n}");
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut m) = self.jobs.running.lock() {
            m.insert(id.clone(), cancel.clone());
        }
        if let Ok(mut s) = self.started.lock() {
            s.push(id.clone());
        }
        Job { id, sink: self.sink.clone(), cancel, gate: Gate::closed(), jobs: Arc::downgrade(&self.jobs), finished: false }
    }
}

/// A long-running action. Dropping it without [`Job::finish`] reports an
/// internal error, so a caller never waits forever.
pub struct Job {
    id: String,
    sink: Arc<dyn Sink>,
    cancel: Arc<AtomicBool>,
    gate: Arc<Gate>,
    jobs: Weak<Jobs>,
    finished: bool,
}

impl Job {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Set by `job.cancel` or when the caller disconnects.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// The cancellation flag, for code that already takes an `&AtomicBool`.
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    /// Runs `f` once if the job is cancelled (by `job.cancel`, the caller
    /// disconnecting, or the server stopping), for work that must be told
    /// rather than polled. Runs it now if the job is already cancelled.
    pub fn on_cancel(&self, f: impl FnOnce() + Send + 'static) {
        if self.is_cancelled() {
            return f();
        }
        if let Some(jobs) = self.jobs.upgrade() {
            if let Ok(mut h) = jobs.on_cancel.lock() {
                h.insert(self.id.clone(), Box::new(f));
            }
            // Cancelled between the check and the insert: run it now.
            if self.is_cancelled() {
                if let Some(h) = jobs.on_cancel.lock().ok().and_then(|mut h| h.remove(&self.id)) {
                    h();
                }
            }
        }
    }

    pub fn progress(&self, fraction: Option<f32>, message: &str) {
        let p = JobProgress { job: self.id.clone(), fraction: fraction.map(|f| f.clamp(0.0, 1.0)), message: message.into() };
        self.gate.send(&*self.sink, Message::notification(method::JOB_PROGRESS, serde_json::to_value(p).unwrap_or_default()));
    }

    /// Reports the outcome. A cancelled job reports `cancelled` whatever `result` says.
    pub fn finish(mut self, result: Result<InvokeResult, LinkError>) {
        self.send_done(result);
    }

    fn send_done(&mut self, result: Result<InvokeResult, LinkError>) {
        if self.finished {
            return;
        }
        self.finished = true;
        let done = match result {
            _ if self.is_cancelled() => {
                JobDone { job: self.id.clone(), status: "cancelled".into(), result: InvokeResult::default(), error: Some(LinkError::cancelled()) }
            }
            Ok(r) => JobDone { job: self.id.clone(), status: "success".into(), result: r, error: None },
            Err(e) if e.code == ErrorCode::Cancelled => {
                JobDone { job: self.id.clone(), status: "cancelled".into(), result: InvokeResult::default(), error: Some(e) }
            }
            Err(e) => JobDone { job: self.id.clone(), status: "error".into(), result: InvokeResult::message(e.message.clone()), error: Some(e) },
        };
        self.gate.send(&*self.sink, Message::notification(method::JOB_DONE, serde_json::to_value(done).unwrap_or_default()));
        if let Some(jobs) = self.jobs.upgrade() {
            jobs.finish(&self.id);
        }
    }

    /// What [`Handler::invoke`] returns for this job.
    pub fn ticket(&self) -> JobTicket {
        JobTicket { id: self.id.clone(), sink: self.sink.clone(), gate: self.gate.clone() }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !self.finished {
            self.send_done(Err(LinkError::internal("the job ended without a result")));
        }
    }
}

/// Serializes writes to one connection.
struct Conn {
    stream: Arc<Stream>,
    io: transport::IoControl,
    write: Mutex<()>,
    alive: AtomicBool,
    topics: Mutex<Vec<String>>,
}

impl Sink for Conn {
    fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
        self.io.close(&self.stream);
    }
    fn send(&self, m: &Message) -> bool {
        if !self.alive.load(Ordering::SeqCst) {
            return false;
        }
        let _g = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let Some(line) = line_that_fits(m) else { return true };
        let mut out = ArcWrite(&self.stream, &self.io);
        let ok = std::io::Write::write_all(&mut out, line.as_bytes()).and_then(|()| std::io::Write::flush(&mut out)).is_ok();
        if !ok {
            // Half a line may be on the wire, so nothing more can be said here. Close it: the caller learns at
            // once instead of waiting out its timeout (a job's caller has none).
            self.close();
        }
        ok
    }
}

/// `m` as a line. The other side ends a connection at a line over [`wire::MAX_LINE`], so a result that is too large
/// goes out as the error it is (big results belong in files, SPEC §5); an event that is too large is left out.
fn line_that_fits(m: &Message) -> Option<String> {
    let line = m.to_line();
    if line.len() <= wire::MAX_LINE {
        return Some(line);
    }
    let error = LinkError::too_large(wire::MAX_LINE as u64);
    if let Some(id) = m.id {
        return Some(Message::response(id, Err(error)).to_line());
    }
    if m.method.as_deref() != Some(method::JOB_DONE) {
        return None;
    }
    let job = m.params().get("job").and_then(Value::as_str).unwrap_or_default().to_string();
    let done = JobDone { job, status: "error".into(), result: InvokeResult::message(error.message.clone()), error: Some(error) };
    Some(Message::notification(method::JOB_DONE, serde_json::to_value(done).unwrap_or_default()).to_line())
}

struct ArcRead(Arc<Stream>, transport::IoControl);

impl std::io::Read for ArcRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.1.read(&self.0, buf)
    }
}
struct ArcWrite<'a>(&'a Stream, &'a transport::IoControl);
impl std::io::Write for ArcWrite<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.1.write(self.0, buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.1.flush(self.0)
    }
}

/// Identity of the serving app.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub app: PeerInfo,
    pub locations: Locations,
}

struct Inner {
    config: ServerConfig,
    handler: Arc<dyn Handler>,
    token: String,
    address: String,
    jobs: Arc<Jobs>,
    conns: Mutex<Vec<Weak<Conn>>>,
    stopping: AtomicBool,
    #[cfg(feature = "trayhost")]
    tray_host: Mutex<Option<crate::trayhost::TrayHostServer>>,
}

/// A running Link server. Dropping it stops listening and removes the endpoint file.
pub struct Server {
    inner: Arc<Inner>,
    accept: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Server {
    /// Binds the endpoint and starts the accept thread.
    ///
    /// Fails with `AddrInUse` if a live instance of the same app already
    /// answers on its endpoint. A stale endpoint (dead process) is replaced.
    pub fn start(config: ServerConfig, handler: Arc<dyn Handler>) -> std::io::Result<Server> {
        #[cfg(feature = "trayhost")]
        {
            Self::start_inner(config, handler, None)
        }
        #[cfg(not(feature = "trayhost"))]
        {
            Self::start_inner(config, handler)
        }
    }

    /// Publish a Tools endpoint with tray hosting ready before any connection
    /// can subscribe. Publish the enabled manifest after this returns.
    #[cfg(feature = "trayhost")]
    pub fn start_with_tray_host(config: ServerConfig, handler: Arc<dyn Handler>, host: crate::trayhost::TrayHostServer) -> std::io::Result<Server> {
        Self::start_inner(config, handler, Some(host))
    }

    fn start_inner(
        config: ServerConfig,
        handler: Arc<dyn Handler>,
        #[cfg(feature = "trayhost")] host: Option<crate::trayhost::TrayHostServer>,
    ) -> std::io::Result<Server> {
        let loc = &config.locations;
        paths::ensure_private_dir(&loc.runtime)?;
        let _ = endpoint::prune_stale(loc);
        if crate::client::probe(loc, &config.app.id, &config.app).is_some() {
            return Err(std::io::Error::new(std::io::ErrorKind::AddrInUse, format!("{} is already serving the Link", config.app.id)));
        }
        let addr = transport::address_for(loc, &config.app.id)?;
        #[cfg(unix)]
        let _ = std::fs::remove_file(&addr.address);
        let listener = transport::listen(&addr.address)?;
        let token = endpoint::new_token()?;
        endpoint::write(
            loc,
            &config.app.id,
            &EndpointInfo {
                protocol: wire::SUPPORTED_PROTOCOLS.to_vec(),
                transport: addr.transport.into(),
                address: addr.address.clone(),
                pid: std::process::id(),
                started_at: manifest::now_rfc3339(),
                token: token.clone(),
            },
        )?;
        let inner = Arc::new(Inner {
            config,
            handler,
            token,
            address: addr.address,
            jobs: Arc::new(Jobs::default()),
            conns: Mutex::new(Vec::new()),
            stopping: AtomicBool::new(false),
            #[cfg(feature = "trayhost")]
            tray_host: Mutex::new(host),
        });
        let accept = inner.clone();
        let handle = std::thread::Builder::new().name("arcade-link-accept".into()).spawn(move || {
            for conn in listener.incoming() {
                if accept.stopping.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = conn else {
                    // Out of file descriptors, say: `accept` fails again right away, so don't spin on it.
                    std::thread::sleep(ACCEPT_RETRY);
                    continue;
                };
                let inner = accept.clone();
                let _ = std::thread::Builder::new().name("arcade-link-conn".into()).spawn(move || serve(inner, stream));
            }
        })?;
        Ok(Server { inner, accept: Mutex::new(Some(handle)) })
    }

    /// Tells subscribers that this app's actions or availability changed.
    pub fn notify_changed(&self) {
        let m = Message::notification(method::APP_CHANGED, json!({ "app": self.inner.config.app.id }));
        for c in self.subscribers(method::APP_CHANGED) {
            c.send(&m);
        }
    }

    /// Tells subscribers to `app.event` that `event` happened here, with what it made (`data`: text, files).
    /// Box's Flows start on these. List each event in the manifest's `events` so they can be chosen.
    pub fn publish_event(&self, event: &str, data: serde_json::Value) {
        let m = Message::notification(method::APP_EVENT, json!({ "app": self.inner.config.app.id, "event": event, "data": data }));
        for c in self.subscribers(method::APP_EVENT) {
            c.send(&m);
        }
    }

    /// Link 1.4: tells `app.event` subscribers that one of this app's own global shortcuts fired
    /// (`event: "shortcut.used"`, `data.text`: the shortcut's id from the manifest's `shortcuts`). List
    /// [`crate::manifest::EventInfo::shortcut_used`] in the manifest's `events`.
    pub fn publish_shortcut_used(&self, shortcut_id: &str) {
        self.publish_event(crate::manifest::events::SHORTCUT_USED, json!({ "text": shortcut_id }));
    }

    pub fn notify_menu_changed(&self) {
        let m = Message::notification(method::APP_CHANGED, json!({"app": self.inner.config.app.id, "menu": true}));
        for c in self.subscribers(method::APP_CHANGED) {
            c.send(&m);
        }
    }

    /// Attach before publishing Tools' trayHost.enabled manifest. No app
    /// needs this unless it is serving the tray.host topic.
    #[cfg(feature = "trayhost")]
    pub fn attach_tray_host(&self, host: crate::trayhost::TrayHostServer) {
        *self.inner.tray_host.lock().unwrap_or_else(|e| e.into_inner()) = Some(host);
    }

    fn subscribers(&self, topic: &str) -> Vec<Arc<Conn>> {
        let mut conns = self.inner.conns.lock().unwrap_or_else(|e| e.into_inner());
        conns.retain(|w| w.strong_count() > 0);
        conns.iter().filter_map(Weak::upgrade).filter(|c| c.topics.lock().map(|t| t.iter().any(|x| topic_matches(x, topic))).unwrap_or(false)).collect()
    }

    /// Jobs are running (an update should wait).
    pub fn busy(&self) -> bool {
        self.inner.jobs.count() > 0
    }

    pub fn address(&self) -> &str {
        &self.inner.address
    }

    /// Stops accepting, removes the endpoint file and cancels running jobs.
    pub fn stop(&self) {
        if self.inner.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        endpoint::remove_if_ours(&self.inner.config.locations, &self.inner.config.app.id, &self.inner.token);
        self.inner.jobs.cancel_all();
        for conn in self.inner.conns.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade) {
            conn.close();
        }
        // Close live connections too: switched off means no longer served,
        // and on Windows their pipe instances would block the next listener.
        // Aborting a connection's pending read ends its thread, which closes
        // the pipe; repeat until all are gone, as one may be between reads.
        #[cfg(windows)]
        {
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            loop {
                let live: Vec<Arc<Conn>> = self.inner.conns.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade).collect();
                if live.is_empty() || std::time::Instant::now() >= deadline {
                    break;
                }
                for conn in &live {
                    transport::cancel_io(&conn.stream);
                }
                drop(live);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        // Wake the accept thread so it sees `stopping` and drops the listener,
        // and wait (briefly) until it has: a Windows pipe name can't be served
        // again while the old listener still holds it.
        let handle = self.accept.lock().unwrap_or_else(|e| e.into_inner()).take();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while let Some(h) = &handle {
            if h.is_finished() || std::time::Instant::now() >= deadline {
                break;
            }
            let _ = transport::connect(&self.inner.address, Duration::from_millis(100));
            std::thread::sleep(Duration::from_millis(5));
        }
        if let Some(h) = handle.filter(|h| h.is_finished()) {
            let _ = h.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn topic_matches(subscribed: &str, topic: &str) -> bool {
    subscribed == topic || subscribed.strip_suffix('*').is_some_and(|p| topic.starts_with(p))
}

fn serve(inner: Arc<Inner>, stream: Stream) {
    if !transport::peer_is_same_user(&stream) {
        return;
    }
    let stream = Arc::new(stream);
    let Ok(io) = transport::IoControl::new() else { return };
    let _ = io.send_timeout(&stream, Some(Duration::from_millis(150)));
    let conn = Arc::new(Conn { stream: stream.clone(), io: io.clone(), write: Mutex::new(()), alive: AtomicBool::new(true), topics: Mutex::new(Vec::new()) });
    let mut reader = LineReader::new(ArcRead(stream.clone(), io.clone()));
    let _ = io.recv_timeout(&stream, Some(HELLO_TIMEOUT));
    let peer = match handshake(&inner, &conn, &mut reader) {
        Some(p) => p,
        None => return,
    };
    let _ = io.recv_timeout(&stream, None);
    if let Ok(mut conns) = inner.conns.lock() {
        conns.retain(|w| w.strong_count() > 0);
        conns.push(Arc::downgrade(&conn));
    }
    // `stop` closes the connections it finds listed; this one may have come just after.
    if inner.stopping.load(Ordering::SeqCst) {
        return;
    }
    let mut mine: Vec<String> = Vec::new();
    while let Ok(Some(m)) = reader.read_message() {
        if inner.stopping.load(Ordering::SeqCst) {
            break;
        }
        let Some(id) = m.id else { continue };
        let method = m.method.clone().unwrap_or_default();
        let reply = match method.as_str() {
            method::DESCRIBE => Ok(json!({ "actions": inner.handler.describe(), "methods": inner.handler.methods() })),
            method::INVOKE => {
                mine.extend(invoke(&inner, &conn, &peer, &m, id));
                continue;
            }
            method::JOB_CANCEL => {
                let job = m.params().get("job").and_then(Value::as_str).unwrap_or_default();
                Ok(json!({ "cancelled": inner.jobs.cancel(job) }))
            }
            method::SUBSCRIBE => {
                let topics: Vec<String> = m
                    .params()
                    .get("topics")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                #[cfg(feature = "trayhost")]
                if topics.iter().any(|t| t == method::TRAY_HOST) && inner.tray_host.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                    conn.send(&Message::response(id, Err(LinkError::unsupported_method(method::TRAY_HOST))));
                    continue;
                }
                if let Ok(mut t) = conn.topics.lock() {
                    t.clone_from(&topics);
                }
                #[cfg(feature = "trayhost")]
                if let Some(host) = inner.tray_host.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    host.unsubscribe(conn.clone());
                    if topics.iter().any(|t| topic_matches(t, method::TRAY_HOST)) {
                        host.subscribe(&peer, conn.clone());
                    }
                }
                Ok(json!({ "topics": topics }))
            }
            method::APP_STATUS => Ok(json!({
                "id": inner.config.app.id,
                "version": inner.config.app.version,
                "pid": std::process::id(),
                "protocol": wire::PROTOCOL_VERSION,
                "busy": inner.jobs.count() > 0,
                "jobs": inner.jobs.count(),
                "status": inner.handler.status(),
            })),
            method::APP_ACTIVATE => inner.handler.activate().map(|_| json!({ "activated": true })),
            optional if method::OPTIONAL.contains(&optional) => {
                if !inner.handler.methods().iter().any(|m| m == optional) {
                    Err(LinkError::unsupported_method(optional))
                } else {
                    optional_call(&inner, &conn, id, optional, m.params())
                }
            }
            method::APP_QUIT => {
                let force = m.params().get("force").and_then(Value::as_bool).unwrap_or(false);
                if inner.jobs.count() > 0 && !force {
                    Err(LinkError::busy())
                } else {
                    conn.send(&Message::response(id, Ok(json!({ "quitting": true }))));
                    let _ = inner.handler.quit();
                    continue;
                }
            }
            method::HELLO => Err(LinkError::internal("hello was already sent")),
            other => Err(LinkError::unsupported_method(other)),
        };
        if method == method::APP_RESTART && reply == Ok(Value::Null) {
            continue;
        }
        conn.send(&Message::response(id, reply));
    }
    conn.alive.store(false, Ordering::SeqCst);
    // Nobody is left to receive these jobs' results.
    for job in mine {
        inner.jobs.cancel(&job);
    }
}

fn optional_call(inner: &Inner, conn: &Conn, id: u64, name: &str, params: &Value) -> Result<Value, LinkError> {
    let field = |key| params.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| LinkError::denied("invalid_params"));
    match name {
        method::APP_SETTINGS => inner.handler.settings().map(|_| json!({"opened": true})),
        method::APP_RESTART => {
            let mode = match params.get("mode") {
                None => "normal",
                Some(v) => v.as_str().ok_or_else(|| LinkError::denied("invalid_mode"))?,
            };
            if !["normal", "force"].contains(&mode) {
                return Err(LinkError::denied("invalid_mode"));
            }
            if inner.jobs.count() > 0 && mode != "force" {
                return Err(LinkError::busy());
            }
            inner.handler.restart_ready(mode)?;
            // A restart can end the process, just like quit; acknowledge first.
            conn.send(&Message::response(id, Ok(json!({"restarting": true}))));
            let _ = inner.handler.restart(mode);
            // The caller must not send a second response (handled by serve).
            Ok(Value::Null)
        }
        method::APP_MENU => inner.handler.menu().map(|items| json!({"items": items})),
        method::APP_MENU_INVOKE => inner.handler.menu_invoke(field("id")?).map(|_| {
            let message = Message::notification(method::APP_CHANGED, json!({"app": inner.config.app.id, "menu": true}));
            for conn in inner.conns.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade) {
                if conn.topics.lock().is_ok_and(|t| t.iter().any(|t| topic_matches(t, method::APP_CHANGED))) {
                    conn.send(&message);
                }
            }
            json!({"done": true})
        }),
        method::APP_SHORTCUTS_SET => {
            // An empty accelerator clears the binding (Link 1.4, SPEC 8.5: "Take it from <App>").
            let raw = params.get("accelerator").and_then(Value::as_str).ok_or_else(|| LinkError::denied("invalid_params"))?;
            let key =
                if raw.trim().is_empty() { String::new() } else { crate::accelerator::normalize(raw).map_err(|_| LinkError::denied("invalid_accelerator"))? };
            inner.handler.shortcuts_set(field("id")?, &key).map(|r| json!(r))
        }
        method::APP_SETTINGS_EXPORT => inner.handler.settings_export().map(|outputs| json!({"outputs": outputs})),
        method::SEARCH_QUERY => {
            let query = search_query_params(params)?;
            let limit = query.effective_limit();
            inner.handler.search_query(&query).map(|items| json!({"items": crate::search::clamp_answer(items, limit)}))
        }
        method::SEARCH_RUN => {
            let request = crate::search::SearchRunRequest::from_params(params).ok_or_else(|| LinkError::denied("invalid_params"))?;
            inner.handler.search_run(&request).map(|r| r.to_value())
        }
        method::APP_SETTINGS_IMPORT => {
            let inputs: Vec<crate::Content> =
                serde_json::from_value(params.get("inputs").cloned().unwrap_or(Value::Null)).map_err(|_| LinkError::denied("invalid_inputs"))?;
            if inputs.is_empty() || inputs.iter().any(|c| c.kind != "file/any" || c.path.is_none()) {
                return Err(LinkError::denied("invalid_inputs"));
            }
            inner.handler.settings_import(&inputs).map(|r| json!(r))
        }
        _ => Err(LinkError::unsupported_method(name)),
    }
}

/// `search.query` parameters: `query` must be a string (empty is allowed: a provider may answer with recent rows).
fn search_query_params(params: &Value) -> Result<crate::search::SearchQuery, LinkError> {
    let invalid = || LinkError::denied("invalid_params");
    let query = params.get("query").and_then(Value::as_str).ok_or_else(invalid)?;
    let limit = match params.get("limit") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().ok_or_else(invalid)?.min(u32::MAX as u64) as u32),
    };
    let source = params.get("context").and_then(|c| c.get("source")).and_then(Value::as_str).unwrap_or_default();
    Ok(crate::search::SearchQuery { query: query.into(), limit, context: crate::search::SearchContext { source: source.into() } })
}

fn handshake(inner: &Inner, conn: &Conn, reader: &mut LineReader<ArcRead>) -> Option<PeerInfo> {
    let m = reader.read_message().ok()??;
    let id = m.id?;
    if m.method.as_deref() != Some(method::HELLO) {
        conn.send(&Message::response(id, Err(LinkError::denied(reason::TOKEN).with_reason("hello must come first"))));
        return None;
    }
    let p = m.params();
    let token = p.get("token").and_then(Value::as_str).unwrap_or_default();
    if !endpoint::token_eq(token, &inner.token) {
        conn.send(&Message::response(id, Err(LinkError::denied(reason::TOKEN))));
        return None;
    }
    // A hello without `protocol` comes from a legacy peer, which speaks 1.
    let theirs: Vec<u32> = match p.get("protocol") {
        None => vec![1],
        Some(v) => v.as_array().map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u32)).collect()).unwrap_or_default(),
    };
    let Some(version) = wire::negotiate(&theirs, wire::SUPPORTED_PROTOCOLS) else {
        conn.send(&Message::response(id, Err(wire::version_mismatch(&theirs))));
        return None;
    };
    let peer: PeerInfo = p.get("client").cloned().and_then(|c| serde_json::from_value(c).ok()).unwrap_or_default();
    conn.send(&Message::response(id, Ok(json!({ "server": inner.config.app, "protocol": version }))));
    Some(peer)
}

/// Runs `invoke`; returns the ids of jobs it started.
fn invoke(inner: &Inner, conn: &Arc<Conn>, peer: &PeerInfo, m: &Message, id: u64) -> Vec<String> {
    let request: InvokeRequest = match serde_json::from_value(m.params().clone()) {
        Ok(r) => r,
        Err(e) => {
            conn.send(&Message::response(id, Err(LinkError::unsupported(format!("invalid invoke: {e}")))));
            return Vec::new();
        }
    };
    let ctx = InvokeContext { sink: conn.clone(), jobs: inner.jobs.clone(), peer: peer.clone(), started: Mutex::new(Vec::new()) };
    let outcome = inner.handler.invoke(request, &ctx);
    let started = ctx.started.into_inner().unwrap_or_default();
    match outcome {
        Ok(Reply::Done(result)) => {
            conn.send(&Message::response(id, Ok(serde_json::to_value(result).unwrap_or_default())));
        }
        Ok(Reply::Job(ticket)) => {
            conn.send(&Message::response(id, Ok(json!({ "job": ticket.id() }))));
            ticket.open();
        }
        Err(e) => {
            conn.send(&Message::response(id, Err(e)));
        }
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_over_the_line_limit_becomes_an_error_the_caller_can_read() {
        let big = json!({ "message": "x".repeat(wire::MAX_LINE) });
        let line = line_that_fits(&Message::response(7, Ok(big.clone()))).unwrap();
        let m: Message = serde_json::from_str(&line).unwrap();
        assert_eq!((m.id, m.error.unwrap().code), (Some(7), ErrorCode::TooLarge));

        let done = Message::notification(method::JOB_DONE, json!({ "job": "j-3", "status": "success", "result": big.clone() }));
        let m: Message = serde_json::from_str(&line_that_fits(&done).unwrap()).unwrap();
        let done: JobDone = serde_json::from_value(m.params().clone()).unwrap();
        assert_eq!((done.job.as_str(), done.status.as_str(), done.error.unwrap().code), ("j-3", "error", ErrorCode::TooLarge));

        assert!(line_that_fits(&Message::notification(method::APP_EVENT, big)).is_none());
        let small = Message::response(1, Ok(json!({})));
        assert_eq!(line_that_fits(&small).unwrap(), small.to_line());
    }
}
