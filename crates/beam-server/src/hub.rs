//! One actor per open model (backlog 69, 19.2; collaboration concept §3): a tokio task that owns
//! the model's [`Authority`] and handles every message for it in arrival order, so the order of
//! transactions is simply the order of its queue.
//!
//! - **Load on demand:** the first `join` (or download) of a model starts its actor, which loads
//!   the latest snapshot and replays the stored transactions after it.
//! - **Stored before acknowledged:** a committed transaction goes to the store first; only then
//!   does the sender get `ack` and everyone else `applied` (COLLAB-4). If the store fails, the
//!   actor drops its state, refuses its connections and the next join loads again from the store.
//! - **Snapshots** every `snapshot_every` transactions and when the last connection leaves.
//! - **Unload when idle:** with no connection for `idle_unload_seconds`, the actor writes a
//!   snapshot and ends. A request racing with the unload finds its answer dropped and asks again,
//!   which starts a new actor.
//! - **Event streams** (`/api/v1`) are no connections: they hear of what was stored from the hub ([`Hub::news`]) and
//!   read what they missed from the store. So a model is unloaded while programs listen to it.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use archimate_core::archive;
use archimate_core::edit::{Command, EditError, LoggedTransaction};
use archimate_core::index::{Indexed, ModelIndex};
use archimate_core::sync::{Applied, Authority, Peer, PeerState, Presence, Role, ServerMsg};
use archimate_core::Model;
use base64::Engine;
use tokio::sync::{mpsc, oneshot, watch, OnceCell};

use crate::auth::random_hex;
use crate::metrics::{self, Metrics};
use crate::store::{ApiRequest, Store, StoreError, User};

/// How many transactions before the latest snapshot a loaded model keeps in its log, so that a
/// client that was away can catch up (and undo its own changes) across a reload.
pub const HISTORY: u64 = 1000;

/// Reasons in `refused` (the connection is closed after it).
pub mod reason {
    /// `join` named another protocol version than `sync::PROTOCOL`.
    pub const PROTOCOL: &str = "protocol";
    /// No model with that id.
    pub const NOT_FOUND: &str = "not-found";
    /// The user has no role on the model (or lost it while connected).
    pub const NO_ACCESS: &str = "no-access";
    /// The first message was not a `join`, a message could not be read, or the `join` named
    /// another model than the URL.
    pub const BAD_REQUEST: &str = "bad-request";
    /// The session ended while connected (sign-out, a new password, the account disabled or deleted).
    pub const SIGNED_OUT: &str = "signed-out";
    /// More commands per second than allowed.
    pub const RATE_LIMIT: &str = "rate-limit";
    /// The user has as many connections open as one may have.
    pub const TOO_MANY_CONNECTIONS: &str = "too-many-connections";
    /// No `join` in time, or the client stopped answering.
    pub const TIMEOUT: &str = "timeout";
    /// The model could not be loaded.
    pub const UNAVAILABLE: &str = "unavailable";
    /// The store could not keep a transaction; join again.
    pub const STORAGE: &str = "storage";
    /// The server is stopping.
    pub const SHUTDOWN: &str = "shutdown";
}

#[derive(Debug, Clone)]
pub struct HubSettings {
    pub snapshot_every: u64,
    pub idle_unload: Duration,
    /// Messages waiting for one connection; a client that falls further behind is disconnected.
    pub outbound: usize,
    /// The largest message a client may send (told in `joined`).
    pub max_message: usize,
    /// The largest model, unpacked.
    pub max_model: usize,
    pub metrics: Arc<Metrics>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum HubError {
    #[error("the server is shutting down")]
    Closing,
    #[error("{0}")]
    Load(String),
    #[error("the model did not answer")]
    Unavailable,
}

/// A model as it was at one version, to read from outside its actor: a search or an export takes its
/// time without holding up the people who edit.
pub struct ModelState {
    pub version: u64,
    pub model: Model,
    index: OnceLock<ModelIndex>,
}

impl ModelState {
    /// With the index, which the first to ask builds.
    pub fn indexed(&self) -> Indexed<'_> {
        Indexed { model: &self.model, index: self.index.get_or_init(|| ModelIndex::build(&self.model)) }
    }
}

/// The transaction of a model that was stored last, for those who listen; `None`: none since they do.
pub type News = Option<Arc<Stored>>;

/// A stored transaction, and its text for the event streams, which the first of them writes.
pub struct Stored {
    pub transaction: Arc<LoggedTransaction>,
    pub text: OnceCell<axum::body::Bytes>,
}

/// The open models.
#[derive(Clone)]
pub struct Hub(Arc<Inner>);

struct Inner {
    actors: Mutex<HashMap<String, Handle>>,
    store: Arc<dyn Store>,
    settings: HubSettings,
    next: AtomicU64,
    closing: AtomicBool,
    /// By model, while someone listens.
    news: Mutex<HashMap<String, watch::Sender<News>>>,
}

#[derive(Clone)]
struct Handle {
    tx: mpsc::Sender<Msg>,
    generation: u64,
}

/// Where a client that joins again is: its last version and the mark of it (`Applied::mark`).
pub type At = (u64, Option<String>);

enum Msg {
    Join { user: User, role: Role, at: Option<At>, out: mpsc::Sender<ServerMsg>, reply: oneshot::Sender<Result<(u64, String), String>> },
    Submit { conn: u64, tx: String, command: Box<Command>, ids: Option<u64> },
    Undo { conn: u64, tx: String, of: u64, redo: bool },
    Presence { conn: u64, presence: Presence },
    Leave { conn: u64 },
    File { reply: oneshot::Sender<Result<(u64, Vec<u8>), String>> },
    State { reply: oneshot::Sender<Result<Arc<ModelState>, String>> },
    Version { reply: oneshot::Sender<Result<u64, String>> },
    Write { write: Arc<Write>, reply: oneshot::Sender<Result<Written, String>> },
    Role { user: String, role: Option<Role> },
    Stop { done: oneshot::Sender<()> },
}

impl Msg {
    /// Answer a request the actor will not handle.
    fn fail(self, error: &str) {
        match self {
            Msg::Join { reply, .. } => drop(reply.send(Err(error.to_string()))),
            Msg::File { reply } => drop(reply.send(Err(error.to_string()))),
            Msg::State { reply } => drop(reply.send(Err(error.to_string()))),
            Msg::Version { reply } => drop(reply.send(Err(error.to_string()))),
            Msg::Write { reply, .. } => drop(reply.send(Err(error.to_string()))),
            Msg::Stop { done } => drop(done.send(())),
            _ => {}
        }
    }
}

/// A change that comes without a connection (`/api/v1`): `command` was worked out on version `base`.
pub struct Write {
    pub author: String,
    pub tx: String,
    pub base: u64,
    pub command: Command,
    /// It can only make the model smaller, so it may run on one at its size limit.
    pub only_removes: bool,
    pub request: ApiRequest,
}

/// What became of a [`Write`].
#[derive(Debug)]
pub enum Written {
    /// Stored and sent to everyone who has the model open; its version.
    Done(u64),
    /// The model is not at `base` any more. Nothing happened.
    Moved,
    /// A transaction with this id is there already, and it was no such request.
    Taken,
    Refused(EditError),
}

/// A connection that joined a model: its way to the model's actor.
pub struct Member {
    pub conn: u64,
    /// The connection's id as others see it (`Peer::session`).
    pub session: String,
    tx: mpsc::Sender<Msg>,
}

impl Member {
    /// `false`: the actor is gone.
    pub async fn submit(&self, tx: String, command: Box<Command>, ids: Option<u64>) -> bool {
        self.tx.send(Msg::Submit { conn: self.conn, tx, command, ids }).await.is_ok()
    }

    pub async fn undo(&self, tx: String, of: u64, redo: bool) -> bool {
        self.tx.send(Msg::Undo { conn: self.conn, tx, of, redo }).await.is_ok()
    }

    pub async fn presence(&self, presence: Presence) -> bool {
        self.tx.send(Msg::Presence { conn: self.conn, presence }).await.is_ok()
    }

    pub async fn leave(&self) {
        let _ = self.tx.send(Msg::Leave { conn: self.conn }).await;
    }
}

impl Hub {
    pub fn new(store: Arc<dyn Store>, settings: HubSettings) -> Hub {
        Hub(Arc::new(Inner { actors: Mutex::default(), store, settings, next: AtomicU64::new(1), closing: AtomicBool::new(false), news: Mutex::default() }))
    }

    fn actors(&self) -> std::sync::MutexGuard<'_, HashMap<String, Handle>> {
        self.0.actors.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn listeners(&self) -> std::sync::MutexGuard<'_, HashMap<String, watch::Sender<News>>> {
        self.0.news.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hear of every transaction of `model` once it is stored, whether the model is loaded or not. Who listens
    /// first and reads the store after that misses nothing. Closed when the server stops.
    pub fn news(&self, model: &str) -> Result<watch::Receiver<News>, HubError> {
        let mut listeners = self.listeners();
        if self.0.closing.load(Ordering::SeqCst) {
            return Err(HubError::Closing);
        }
        listeners.retain(|_, l| l.receiver_count() > 0);
        Ok(listeners.entry(model.to_string()).or_insert_with(|| watch::channel(None).0).subscribe())
    }

    fn tell(&self, model: &str, transaction: Arc<LoggedTransaction>) {
        if let Some(l) = self.listeners().get(model) {
            l.send_replace(Some(Arc::new(Stored { transaction, text: OnceCell::new() })));
        }
    }

    fn next_id(&self) -> u64 {
        self.0.next.fetch_add(1, Ordering::Relaxed)
    }

    /// Is `model` loaded now?
    pub fn is_loaded(&self, model: &str) -> bool {
        self.actors().get(model).is_some_and(|h| !h.tx.is_closed())
    }

    /// The ids of the loaded models.
    pub fn loaded(&self) -> Vec<String> {
        self.actors().keys().cloned().collect()
    }

    /// The actor of `model`, started if needed.
    fn handle(&self, model: &str) -> Result<Handle, HubError> {
        if self.0.closing.load(Ordering::SeqCst) {
            return Err(HubError::Closing);
        }
        let mut actors = self.actors();
        if let Some(h) = actors.get(model).filter(|h| !h.tx.is_closed()) {
            return Ok(h.clone());
        }
        let (tx, rx) = mpsc::channel(256);
        let handle = Handle { tx, generation: self.next_id() };
        actors.insert(model.to_string(), handle.clone());
        tokio::spawn(run(self.clone(), model.to_string(), handle.generation, rx));
        Ok(handle)
    }

    /// Forget the actor `generation` of `model` (it ended or is ending).
    fn forget(&self, model: &str, generation: u64) {
        let mut actors = self.actors();
        if actors.get(model).is_some_and(|h| h.generation == generation) {
            actors.remove(model);
        }
    }

    /// Ask the actor of `model`; if it went away meanwhile (unloaded), ask its successor.
    async fn ask<T>(&self, model: &str, make: impl Fn(oneshot::Sender<Result<T, String>>) -> Msg) -> Result<(T, Handle), HubError> {
        for _ in 0..3 {
            let h = self.handle(model)?;
            let (tx, rx) = oneshot::channel();
            if h.tx.send(make(tx)).await.is_err() {
                self.forget(model, h.generation);
                continue;
            }
            match rx.await {
                Ok(Ok(v)) => return Ok((v, h)),
                Ok(Err(e)) => return Err(HubError::Load(e)),
                Err(_) => self.forget(model, h.generation),
            }
        }
        Err(HubError::Unavailable)
    }

    /// Join `model` as `user` with `role`. The connection gets `joined`, then `snapshot` or
    /// `catchup` (when `at` is still in the log), then everything that happens, on `out`.
    pub async fn join(&self, model: &str, user: User, role: Role, at: Option<At>, out: mpsc::Sender<ServerMsg>) -> Result<Member, HubError> {
        let ((conn, session), h) = self.ask(model, |reply| Msg::Join { user: user.clone(), role, at: at.clone(), out: out.clone(), reply }).await?;
        Ok(Member { conn, session, tx: h.tx })
    }

    /// The model's current version and file, as Archi saves it.
    pub async fn file(&self, model: &str) -> Result<(u64, Vec<u8>), HubError> {
        Ok(self.ask(model, |reply| Msg::File { reply }).await?.0)
    }

    /// The model as it is now, to read from it.
    pub async fn state(&self, model: &str) -> Result<Arc<ModelState>, HubError> {
        Ok(self.ask(model, |reply| Msg::State { reply }).await?.0)
    }

    /// The version `model` is at now.
    pub async fn version(&self, model: &str) -> Result<u64, HubError> {
        Ok(self.ask(model, |reply| Msg::Version { reply }).await?.0)
    }

    /// Make a change without a connection. The caller has checked that the author may.
    pub async fn write(&self, model: &str, write: Write) -> Result<Written, HubError> {
        let write = Arc::new(write);
        Ok(self.ask(model, |reply| Msg::Write { write: write.clone(), reply }).await?.0)
    }

    /// A user's role on `model` changed: connections of theirs follow at once (if it is loaded).
    pub async fn set_role(&self, model: &str, user: &str, role: Option<Role>) {
        let handle = self.actors().get(model).cloned();
        if let Some(h) = handle {
            let _ = h.tx.send(Msg::Role { user: user.to_string(), role }).await;
        }
    }

    /// End the event streams and stop every actor: each writes its snapshot and refuses its connections (`shutdown`).
    pub async fn shutdown(&self) {
        self.0.closing.store(true, Ordering::SeqCst);
        self.listeners().clear();
        let handles: Vec<Handle> = self.actors().drain().map(|(_, h)| h).collect();
        let mut waits = Vec::new();
        for h in handles {
            let (done, wait) = oneshot::channel();
            if h.tx.send(Msg::Stop { done }).await.is_ok() {
                waits.push(wait);
            }
        }
        for w in waits {
            let _ = w.await;
        }
    }
}

// ───────────────────────── the actor ─────────────────────────

struct Conn {
    peer: Peer,
    presence: Presence,
    out: mpsc::Sender<ServerMsg>,
}

struct Actor {
    hub: Hub,
    id: String,
    authority: Authority,
    /// In join order.
    conns: BTreeMap<u64, Conn>,
    /// The last version in the store's log.
    stored: u64,
    /// The version of the latest stored snapshot.
    snapshot: u64,
    /// The model's name as the store lists it.
    name: String,
    /// The file at a version, for joins and snapshots.
    file: Option<(u64, Arc<Vec<u8>>)>,
    /// The state handed out last; the next change drops it.
    state: Option<Arc<ModelState>>,
    last_activity: Instant,
    size: Size,
}

/// How large the model is: measured now and then, in between what the changes at most added.
struct Size {
    measured: usize,
    added: usize,
    max: usize,
}

impl Size {
    /// Is there room for another change? Measures the model only when the sum says no and the changes
    /// since the last time matter, so that a model near its limit is not measured for every command. It
    /// may get over it by a hundredth, and by one change.
    fn room(&mut self, model: &Model) -> Result<(), EditError> {
        if self.measured + self.added > self.max && self.added > if self.measured > self.max { 0 } else { self.max / 100 } {
            (self.measured, self.added) = (archive::unpacked_size(model), 0);
        }
        if self.measured > self.max {
            return Err(EditError::ModelTooLarge { size: self.measured, limit: self.max });
        }
        Ok(())
    }

    /// A change was made. Its JSON takes at least as much as what it adds to the file.
    fn add(&mut self, change: &LoggedTransaction) {
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0 += buf.len();
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut count = Count(0);
        serde_json::to_writer(&mut count, &change.ops).expect("ops to JSON");
        self.added += count.0;
    }
}

/// Commands that can only make a model smaller.
fn only_removes(command: &Command) -> bool {
    matches!(
        command,
        Command::DeleteBendpoint { .. }
            | Command::ClearBendpoints { .. }
            | Command::DeleteFromView { .. }
            | Command::DeleteDiagramComponent { .. }
            | Command::DeleteFromModel { .. }
            | Command::DeleteView { .. }
            | Command::DeleteFolder { .. }
            | Command::DeleteModelObjects { .. }
            | Command::RemoveProperties { .. }
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub(crate) fn seed() -> u64 {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).expect("the operating system's random generator");
    u64::from_le_bytes(b)
}

/// The model from its latest snapshot plus the stored transactions after it.
pub(crate) fn load(store: &dyn Store, id: &str) -> Result<(Authority, u64), String> {
    let snapshot = store.latest_snapshot(id).map_err(|e| e.to_string())?.ok_or_else(|| format!("model {id} has no snapshot"))?;
    let model = archive::load_kept(&snapshot.file).map_err(|e| format!("snapshot {} of {id}: {e}", snapshot.version))?;
    if !model.repaired.0.is_empty() {
        tracing::warn!(model = %id, objects = model.repaired.0.len(), "stored with ids missing or there twice: these objects got new ids");
    }
    let log: Vec<LoggedTransaction> = store.transactions_after(id, snapshot.version.saturating_sub(HISTORY)).map_err(|e| e.to_string())?;
    let mut authority = Authority::restore(model, snapshot.version, &log, seed()).map_err(|e| format!("replaying {id}: {e}"))?;
    // The replayed transactions must give the stored ops, or this server would hold another
    // model than its clients saw.
    let replayed: HashMap<u64, &LoggedTransaction> = authority.editor().log().iter().map(|t| (t.seq, t)).collect();
    for stored in log.iter().filter(|t| t.seq > snapshot.version) {
        if replayed.get(&stored.seq).map(|t| &t.ops) != Some(&stored.ops) {
            return Err(format!("transaction {} of {id} replays differently than it was stored", stored.seq));
        }
    }
    authority.set_clock(now_ms);
    Ok((authority, snapshot.version))
}

/// The core's code for a refusal (`not-found`, `not-allowed`, …).
pub(crate) fn refusal_code(e: &EditError) -> String {
    serde_json::to_value(e).ok().and_then(|v| v.get("error")?.as_str().map(String::from)).unwrap_or_else(|| "refused".into())
}

/// A colour per user for avatars and selection outlines.
fn color(user: &str) -> String {
    const COLORS: [&str; 8] = ["#e11d48", "#2563eb", "#16a34a", "#d97706", "#7c3aed", "#0891b2", "#db2777", "#65a30d"];
    let h = user.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    COLORS[(h % COLORS.len() as u64) as usize].to_string()
}

async fn run(hub: Hub, id: String, generation: u64, mut rx: mpsc::Receiver<Msg>) {
    let store = hub.0.store.clone();
    let model = id.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        let (authority, snapshot) = load(&*store, &model)?;
        let size = archive::unpacked_size(authority.model());
        Ok((authority, snapshot, size))
    });
    let (authority, snapshot, size) = match loaded.await.unwrap_or_else(|e| Err(format!("loading failed: {e}"))) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(model = %id, error = %e, "cannot load the model");
            hub.forget(&id, generation);
            rx.close();
            while let Some(msg) = rx.recv().await {
                msg.fail(&e);
            }
            return;
        }
    };
    let version = authority.version();
    tracing::info!(model = %id, version, snapshot, "model loaded");
    let name = authority.model().common.name.clone().unwrap_or_default();
    let mut actor = Actor {
        hub: hub.clone(),
        id: id.clone(),
        authority,
        conns: BTreeMap::new(),
        stored: version,
        snapshot,
        name,
        file: None,
        state: None,
        last_activity: Instant::now(),
        size: Size { measured: size, added: 0, max: hub.0.settings.max_model },
    };
    let idle = hub.0.settings.idle_unload;
    let mut tick = tokio::time::interval((idle / 2).clamp(Duration::from_millis(20), Duration::from_secs(30)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let Some(msg) = msg else { break };
                actor.last_activity = Instant::now();
                if let Msg::Stop { done } = msg {
                    actor.close(reason::SHUTDOWN).await;
                    let _ = done.send(());
                    tracing::info!(model = %id, "model closed (shutdown)");
                    return;
                }
                if let Err(e) = actor.handle(msg).await {
                    tracing::error!(model = %id, error = %e, "storing a transaction failed; the model is closed and loads again from storage");
                    for c in actor.conns.values() {
                        let _ = c.out.try_send(ServerMsg::Refused { reason: reason::STORAGE.into() });
                    }
                    actor.conns.clear();
                    hub.forget(&id, generation);
                    rx.close();
                    while let Some(msg) = rx.recv().await {
                        msg.fail(reason::STORAGE);
                    }
                    return;
                }
            }
            _ = tick.tick() => {
                if actor.conns.is_empty() && actor.last_activity.elapsed() >= idle {
                    actor.snapshot_if_behind().await;
                    hub.forget(&id, generation);
                    rx.close();
                    // Requests that arrived meanwhile: their answers are dropped, they ask again.
                    while let Some(msg) = rx.recv().await {
                        drop(msg);
                    }
                    tracing::info!(model = %id, "model unloaded (idle)");
                    return;
                }
            }
        }
    }
    actor.snapshot_if_behind().await;
}

impl Actor {
    async fn handle(&mut self, msg: Msg) -> Result<(), StoreError> {
        match msg {
            Msg::Join { user, role, at, out, reply } => self.join(user, role, at, out, reply),
            Msg::Submit { conn, tx, command, ids } => {
                let Some(author) = self.writer(conn, &tx) else { return Ok(()) };
                let room = if only_removes(&command) || self.authority.knows(&tx) { Ok(()) } else { self.size.room(self.authority.model()) };
                let result = room.and_then(|()| self.authority.submit_with_ids(&author, &tx, *command, ids));
                self.commit(conn, tx, result).await?;
            }
            Msg::Undo { conn, tx, of, redo } => {
                let Some(author) = self.writer(conn, &tx) else { return Ok(()) };
                let result = self.undo(&author, &tx, of, redo);
                self.commit(conn, tx, result).await?;
            }
            Msg::Presence { conn, presence } => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.presence = presence.clone();
                    let session = c.peer.session.clone();
                    self.broadcast(Some(conn), ServerMsg::Presence { session, presence });
                }
            }
            Msg::Leave { conn } => {
                self.remove(conn);
                if self.conns.is_empty() {
                    self.snapshot_if_behind().await;
                }
            }
            Msg::File { reply } => {
                let _ = reply.send(Ok((self.authority.version(), archive::save(self.authority.model()))));
            }
            Msg::State { reply } => {
                let (version, model) = (self.authority.version(), self.authority.model());
                let state = self.state.get_or_insert_with(|| Arc::new(ModelState { version, model: model.clone(), index: OnceLock::new() }));
                let _ = reply.send(Ok(state.clone()));
            }
            Msg::Version { reply } => {
                let _ = reply.send(Ok(self.authority.version()));
            }
            Msg::Write { write, reply } => {
                let written = self.write(&write).await?;
                let _ = reply.send(Ok(written));
            }
            Msg::Role { user, role } => {
                let conns: Vec<u64> = self.conns.iter().filter(|(_, c)| c.peer.user == user).map(|(id, _)| *id).collect();
                for id in conns {
                    match role {
                        Some(role) => {
                            if let Some(c) = self.conns.get_mut(&id) {
                                c.peer.role = role;
                            }
                        }
                        None => {
                            if let Some(c) = self.conns.get(&id) {
                                let _ = c.out.try_send(ServerMsg::Refused { reason: reason::NO_ACCESS.into() });
                            }
                            self.remove(id);
                        }
                    }
                }
            }
            Msg::Stop { done } => drop(done.send(())),
        }
        Ok(())
    }

    /// The author for a change from `conn`, or `None` after refusing a viewer.
    fn writer(&mut self, conn: u64, tx: &str) -> Option<String> {
        let c = self.conns.get(&conn)?;
        if c.peer.role == Role::Viewer {
            self.refused(&EditError::Forbidden);
            self.send(conn, ServerMsg::Reject { tx: tx.to_string(), error: EditError::Forbidden });
            return None;
        }
        Some(c.peer.user.clone())
    }

    /// Per-user undo and redo (19.6): only the author's own changes, against the current model.
    fn undo(&mut self, author: &str, tx: &str, of: u64, redo: bool) -> Result<Applied, EditError> {
        if redo {
            self.authority.redo(author, tx, of)
        } else {
            self.authority.undo(author, tx, of)
        }
    }

    fn join(&mut self, user: User, role: Role, at: Option<At>, out: mpsc::Sender<ServerMsg>, reply: oneshot::Sender<Result<(u64, String), String>>) {
        let conn = self.hub.next_id();
        let session = format!("s-{}", random_hex(8));
        let peer = Peer { session: session.clone(), user: user.id.clone(), name: user.name.clone(), color: color(&user.id), role };
        let peers = self.conns.values().map(|c| PeerState { peer: c.peer.clone(), presence: c.presence.clone() }).collect();
        let joined = ServerMsg::Joined { you: peer.clone(), peers, max_message: Some(self.hub.0.settings.max_message) };
        let state = match at.and_then(|(version, mark)| self.authority.missed(version, mark.as_deref())) {
            Some(transactions) => ServerMsg::Catchup { transactions },
            None => {
                let file = self.file();
                let version = self.authority.version();
                ServerMsg::Snapshot { version, file: base64::engine::general_purpose::STANDARD.encode(&*file), mark: self.authority.mark(version) }
            }
        };
        if out.try_send(joined).is_err() || out.try_send(state).is_err() {
            let _ = reply.send(Err("the connection closed".into()));
            return;
        }
        if reply.send(Ok((conn, session))).is_err() {
            return;
        }
        tracing::info!(model = %self.id, user = %user.id, session = %peer.session, ?role, "joined");
        self.broadcast(None, ServerMsg::PeerJoined { peer: peer.clone() });
        self.conns.insert(conn, Conn { peer, presence: Presence::default(), out });
    }

    /// Answer a committed (or refused) transaction: store it, then `ack` the sender and send
    /// `applied` to everyone else.
    async fn commit(&mut self, conn: u64, tx: String, result: Result<Applied, EditError>) -> Result<(), StoreError> {
        let applied = match result {
            Ok(a) => a,
            Err(error) => {
                self.refused(&error);
                self.send(conn, ServerMsg::Reject { tx, error });
                return Ok(());
            }
        };
        if applied.version <= self.stored {
            // A resend after a reconnect: the same answer, nothing new.
            self.send(conn, ServerMsg::Ack { applied });
            return Ok(());
        }
        self.keep(applied.version, None).await?;
        self.send(conn, ServerMsg::Ack { applied: applied.clone() });
        self.broadcast(Some(conn), ServerMsg::Applied { applied });
        self.snapshot_if_due().await;
        Ok(())
    }

    /// Store the transaction just committed.
    async fn keep(&mut self, version: u64, request: Option<ApiRequest>) -> Result<(), StoreError> {
        self.state = None;
        let logged = Arc::new(self.authority.editor().log().last().cloned().expect("a transaction was committed"));
        self.size.add(&logged);
        let store = self.hub.0.store.clone();
        let (id, transaction) = (self.id.clone(), logged.clone());
        let start = Instant::now();
        let stored = tokio::task::spawn_blocking(move || store.append_request(&id, &transaction, request.as_ref())).await;
        let metrics = &self.hub.0.settings.metrics;
        if let Err(e) = stored.unwrap_or_else(|e| Err(StoreError::Backend(e.to_string()))) {
            metrics.count(metrics::STORE_FAILURES, &[]);
            return Err(e);
        }
        metrics.stored(start.elapsed());
        self.stored = version;
        self.hub.tell(&self.id, logged);
        Ok(())
    }

    fn refused(&self, error: &EditError) {
        self.hub.0.settings.metrics.count(metrics::REFUSALS, &[("code", &refusal_code(error))]);
    }

    async fn snapshot_if_due(&mut self) {
        if self.stored - self.snapshot >= self.hub.0.settings.snapshot_every {
            self.snapshot_if_behind().await;
        }
    }

    /// As a submit of a connection, but only on the version it was worked out on; everyone hears of it.
    async fn write(&mut self, w: &Write) -> Result<Written, StoreError> {
        if self.authority.version() != w.base {
            return Ok(Written::Moved);
        }
        let room = if w.only_removes || self.authority.knows(&w.tx) { Ok(()) } else { self.size.room(self.authority.model()) };
        let applied = match room.and_then(|()| self.authority.submit(&w.author, &w.tx, w.command.clone())) {
            Err(e) => {
                self.refused(&e);
                return Ok(Written::Refused(e));
            }
            Ok(a) if a.version <= self.stored => return Ok(Written::Taken),
            Ok(a) => a,
        };
        let version = applied.version;
        self.keep(version, Some(w.request.clone())).await?;
        self.broadcast(None, ServerMsg::Applied { applied });
        self.snapshot_if_due().await;
        Ok(Written::Done(version))
    }

    fn send(&mut self, conn: u64, msg: ServerMsg) {
        let full = self.conns.get(&conn).is_some_and(|c| c.out.try_send(msg).is_err());
        if full {
            self.remove(conn);
        }
    }

    fn broadcast(&mut self, except: Option<u64>, msg: ServerMsg) {
        let gone: Vec<u64> = self.conns.iter().filter(|(id, c)| Some(**id) != except && c.out.try_send(msg.clone()).is_err()).map(|(id, _)| *id).collect();
        for id in gone {
            self.remove(id);
        }
    }

    /// The connection is gone (left, too slow, or lost access): the others hear `peerLeft`.
    fn remove(&mut self, conn: u64) {
        if let Some(c) = self.conns.remove(&conn) {
            tracing::info!(model = %self.id, session = %c.peer.session, "left");
            self.broadcast(None, ServerMsg::PeerLeft { session: c.peer.session });
        }
    }

    /// The model file with every image, at the current version.
    fn file(&mut self) -> Arc<Vec<u8>> {
        let version = self.authority.version();
        match &self.file {
            Some((v, f)) if *v == version => f.clone(),
            _ => {
                let f = Arc::new(archive::save_with_all_images(self.authority.model()));
                self.file = Some((version, f.clone()));
                f
            }
        }
    }

    /// Store a snapshot if transactions came after the last one. A failure is logged only: the
    /// log still has every transaction.
    async fn snapshot_if_behind(&mut self) {
        let version = self.authority.version();
        if version <= self.snapshot {
            return;
        }
        let file = self.file();
        let name = self.authority.model().common.name.clone().unwrap_or_default();
        let rename = (name != self.name).then(|| name.clone());
        let store = self.hub.0.store.clone();
        let id = self.id.clone();
        let result = tokio::task::spawn_blocking(move || {
            store.put_snapshot(&id, version, &file)?;
            if let Some(name) = rename {
                store.rename_model(&id, &name)?;
            }
            Ok::<_, StoreError>(())
        })
        .await;
        match result {
            Ok(Ok(())) => {
                tracing::debug!(model = %self.id, version, "snapshot stored");
                self.snapshot = version;
                self.name = name;
            }
            Ok(Err(e)) => tracing::warn!(model = %self.id, version, error = %e, "storing a snapshot failed"),
            Err(e) => tracing::warn!(model = %self.id, version, error = %e, "storing a snapshot failed"),
        }
    }

    /// Shut down: snapshot, then refuse every connection with `reason`.
    async fn close(&mut self, reason: &str) {
        self.snapshot_if_behind().await;
        for c in self.conns.values() {
            let _ = c.out.try_send(ServerMsg::Refused { reason: reason.into() });
        }
        self.conns.clear();
    }
}
