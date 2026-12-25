//! Live collaboration (backlog 19, `docs/collaboration-concept.md` §3): the messages between a
//! client and the Beam server, and the server's side of the protocol without network or storage
//! ([`Authority`]). The server (`crates/beam-server`), the browser (through WASM) and the tests use
//! these types, so every side speaks one wire format.
//!
//! - A client sends **commands** (intents), never ops: the server runs each one again on the
//!   current model, so a delete still takes what was connected meanwhile (concept §3.1).
//! - The server commits transactions one at a time in arrival order; the version is that order.
//!   It answers the sender with `ack` and everyone else with `applied`, both carrying the ops it
//!   applied, so every client ends with exactly the server's model.
//! - A resent transaction (same `tx`, after a reconnect) gets the same answer again (§6).
//!
//! - An import, a merge or a script run is a command too: it carries the difference it made
//!   ([`crate::edit::Patch`], story 144), which the server merges into the current model.
//! - Undo and redo are per user (§3.6): the server reverts the sender's own transaction against
//!   the current model ([`Authority::undo`]).
//! - The client's side is [`SyncClient`]: a confirmed model, pending transactions on top, rebase.
//!
//! JSON like commands and ops: `{ "type": "submit", "tx": "…", … }`, fields in camelCase.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::edit::{Command, EditError, Editor, LoggedTransaction, Op, TxKind};
use crate::model::Model;

mod base64;
mod client;
pub use base64::{decode as base64_decode, encode as base64_encode};
pub use client::{Notice, NoticeKind, SyncClient, SyncReport, SyncState, SyncStatus};

/// Version of the wire format, sent in `join`; the server refuses a client with another one.
pub const PROTOCOL: u32 = 1;

/// What a user may do with a model (concept §6): viewers get the stream, their submits are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Role {
    Owner,
    Editor,
    Viewer,
}

/// One connection to a model (a browser tab) and who it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Peer {
    /// Server-assigned id of the connection.
    pub session: String,
    /// The user's id (pseudonymous; also the author in the log).
    pub user: String,
    /// The name to show.
    pub name: String,
    /// CSS colour for avatars and selection outlines.
    pub color: String,
    pub role: Role,
}

/// Figures being dragged, so others see the move before it is committed (concept §4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Dragging {
    pub ids: Vec<String>,
    pub dx: i32,
    pub dy: i32,
}

/// Where a user is and what they look at. Never stored, never in the log (concept §4).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Presence {
    /// The view shown in the active editor tab.
    pub view: Option<String>,
    /// Selected ids (diagram objects, connections, concepts in the tree).
    #[serde(default)]
    pub selection: Vec<String>,
    /// Pointer position on `view`, in view coordinates.
    pub pointer: Option<(i32, i32)>,
    pub dragging: Option<Dragging>,
}

/// Client to server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub enum ClientMsg {
    /// Open model `model`. `version`: the last version this client has (a reconnect), so the
    /// server can answer with `catchup` instead of a snapshot.
    Join {
        model: String,
        protocol: u32,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        version: Option<u64>,
        /// The mark of that version ([`Applied::mark`]): the server gives versions a second time
        /// when its database was put back to an earlier state. Without it a client past version 0
        /// gets the whole model. Added with story 171 (optional, so the format stays compatible).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        mark: Option<String>,
    },
    /// A command the client built on server version `base`; `tx` is its own id for it (`tx-…`,
    /// unique), kept when it is resent.
    Submit {
        tx: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        base: u64,
        command: Box<Command>,
        /// The id generator state the sender ran the command with (below 2^53), so the server
        /// creates the same ids and the ids the sender already shows stay. Without it the server
        /// uses its own ids. Added in 0.3.0 (optional, so the format stays compatible).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
        ids: Option<u64>,
    },
    /// Undo one of the sender's own transactions, named by its version (concept §3.6).
    Undo {
        tx: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        base: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        of: u64,
    },
    /// Redo: step forward again over the sender's own undo `of`.
    Redo {
        tx: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        base: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        of: u64,
    },
    /// The sender's presence changed (at most about ten times a second).
    Presence { presence: Presence },
}

/// One transaction as the server committed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Applied {
    /// The model's version after it.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub version: u64,
    /// The sender's transaction id.
    pub tx: String,
    /// The author's user id.
    pub author: String,
    /// Milliseconds since 1970.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub time: i64,
    /// The undo label (`Rename`, `New Business Actor`, …).
    pub label: String,
    /// The ops as applied, in order.
    pub ops: Vec<Op>,
    /// A command (`do`, left out), or an undo or redo of version `of` (concept §3.6). Added in
    /// 0.3.0 (optional, so the format stays compatible).
    #[serde(default, skip_serializing_if = "is_do")]
    #[cfg_attr(feature = "ts", ts(as = "Option<TxKind>", optional))]
    pub kind: TxKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub of: Option<u64>,
    /// A restore from the history (24c): the version whose change it sets back, so every client's
    /// history shows the mark. Added in 0.3.0 (optional, so the format stays compatible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub restores: Option<u64>,
}

fn is_do(kind: &TxKind) -> bool {
    *kind == TxKind::Do
}

impl From<&LoggedTransaction> for Applied {
    fn from(t: &LoggedTransaction) -> Self {
        Applied {
            version: t.seq,
            tx: t.id.clone(),
            author: t.author.clone(),
            time: t.time,
            label: t.label.clone(),
            ops: t.ops.clone(),
            kind: t.kind,
            of: t.of,
            restores: t.restores,
        }
    }
}

impl Applied {
    /// Tells this transaction from any other that ever had its version: two histories of a model
    /// with the same mark at a version are the same up to there. The time is part of it because a
    /// transaction sent again after a restore can be committed a second time under its id.
    pub fn mark(&self) -> String {
        mark(&self.tx, self.time)
    }

    /// As a log entry (its inverses are computed when it is applied).
    pub(crate) fn logged(&self) -> LoggedTransaction {
        LoggedTransaction {
            seq: self.version,
            id: self.tx.clone(),
            time: self.time,
            author: self.author.clone(),
            label: self.label.clone(),
            kind: self.kind,
            command: None,
            of: self.of,
            restores: self.restores,
            ids: 0,
            ops: self.ops.clone(),
            inverse: Default::default(),
        }
    }
}

impl LoggedTransaction {
    /// [`Applied::mark`] of it.
    pub fn mark(&self) -> String {
        mark(&self.id, self.time)
    }
}

fn mark(tx: &str, time: i64) -> String {
    format!("{tx}@{time}")
}

/// Server to client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ServerMsg {
    /// Answer to `join`: this connection, its role and who else is there.
    Joined {
        you: Peer,
        peers: Vec<PeerState>,
        /// The largest message the server takes, in bytes: the client refuses a change over it
        /// (a large import) before it changes anything. Added with story 144 (optional, so the
        /// format stays compatible).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        max_message: Option<usize>,
    },
    /// The whole model at `version`: base64 of the file as `archive::save_with_all_images`
    /// writes it (plain XML, or a ZIP when the model has images).
    Snapshot {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        version: u64,
        file: String,
        /// The mark of `version` for the next `join`; none at version 0. Added with story 171
        /// (optional, so the format stays compatible).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        mark: Option<String>,
    },
    /// The transactions after the version the client sent in `join`, oldest first.
    Catchup {
        transactions: Vec<Applied>,
    },
    /// The sender's transaction was committed.
    Ack {
        applied: Applied,
    },
    /// Someone else's transaction was committed.
    Applied {
        applied: Applied,
    },
    /// The sender's transaction was refused; the model is unchanged.
    Reject {
        tx: String,
        error: EditError,
    },
    PeerJoined {
        peer: Peer,
    },
    PeerLeft {
        session: String,
    },
    Presence {
        session: String,
        presence: Presence,
    },
    /// The connection is refused or closed (unknown model, no access, other protocol version).
    Refused {
        reason: String,
    },
}

/// A peer and its last presence, for a client that just joined.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PeerState {
    pub peer: Peer,
    pub presence: Presence,
}

/// The server's side of the protocol for one model, without network or storage: commits
/// transactions one at a time in arrival order, checks every command against the current model
/// (Archi's rules, ARM, cascades) and remembers which transaction ids it committed, so a resend
/// gets the same answer. The server runs one per open model; tests run it with simulated clients.
pub struct Authority {
    editor: Editor,
    /// Transaction id → its version, for resends.
    committed: HashMap<String, u64>,
    /// The stored model had ids that were missing or there twice (story 159), and got new ones here.
    repaired: bool,
}

impl Authority {
    /// Take over `model` at `version` (its stored version; `0` for a new one). `seed` starts the
    /// id generator; ids of commands come from the client's own generator state anyway.
    pub fn new(model: Model, version: u64, seed: u64) -> Self {
        let mut editor = Editor::restore(model, version, &[], None, seed).expect("an empty log restores");
        editor.without_undo_stacks();
        let repaired = !editor.take_repairs().is_empty();
        Authority { editor, committed: HashMap::new(), repaired }
    }

    pub fn version(&self) -> u64 {
        self.editor.version()
    }

    pub fn model(&self) -> &Model {
        self.editor.model()
    }

    /// The editor holding the model and its log (for storage and history).
    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    /// The clock for the log's times (milliseconds since 1970).
    pub fn set_clock(&mut self, clock: fn() -> i64) {
        self.editor.set_clock(clock);
    }

    /// Commit `command` for `author` as transaction `tx`, with the server's own ids. A `tx`
    /// committed before returns the same result again without running anything.
    pub fn submit(&mut self, author: &str, tx: &str, command: Command) -> Result<Applied, EditError> {
        self.submit_with_ids(author, tx, command, None)
    }

    /// As [`Authority::submit`], with the id generator state the client ran the command with
    /// (`ClientMsg::Submit`'s `ids`): the server's ops then equal the client's, ids included.
    pub fn submit_with_ids(&mut self, author: &str, tx: &str, command: Command, ids: Option<u64>) -> Result<Applied, EditError> {
        if let Some(applied) = self.resent(tx) {
            return Ok(applied);
        }
        self.editor.check_command(&command)?;
        self.editor.set_author(author);
        match ids {
            Some(ids) => self.editor.execute_with_ids(command, ids)?,
            None => self.editor.execute(command)?,
        };
        if self.editor.last_nests_too_deep() {
            self.editor.rollback_last()?;
            return Err(Editor::too_deep());
        }
        Ok(self.committed_as(tx))
    }

    /// Undo `author`'s own transaction at version `of` against the current model (concept §3.6,
    /// [`Editor::revert`]): field changes are set back even if someone changed them since; what it
    /// created is deleted with the cascade; refused with the missing id (`NotFound`) when something
    /// it needs was deleted meanwhile, and `NotUndoable` when it is not the author's own command or
    /// redo, or the log no longer has it.
    pub fn undo(&mut self, author: &str, tx: &str, of: u64) -> Result<Applied, EditError> {
        self.revert(author, tx, of, TxKind::Undo)
    }

    /// Redo: undo `author`'s own undo at version `of`.
    pub fn redo(&mut self, author: &str, tx: &str, of: u64) -> Result<Applied, EditError> {
        self.revert(author, tx, of, TxKind::Redo)
    }

    fn revert(&mut self, author: &str, tx: &str, of: u64, kind: TxKind) -> Result<Applied, EditError> {
        if let Some(applied) = self.resent(tx) {
            return Ok(applied);
        }
        let t = self.editor.logged(of).ok_or(EditError::NotUndoable { seq: of })?;
        let fits = match kind {
            TxKind::Undo => matches!(t.kind, TxKind::Do | TxKind::Redo | TxKind::Replace),
            _ => t.kind == TxKind::Undo,
        };
        if t.author != author || !fits {
            return Err(EditError::NotUndoable { seq: of });
        }
        self.editor.set_author(author);
        self.editor.revert(of, kind)?;
        Ok(self.committed_as(tx))
    }

    /// Answer a client's `submit`, `undo` or `redo`; `None` for the other messages, which are not
    /// transactions. See [`Answer`] for what to send to whom.
    pub fn handle(&mut self, author: &str, msg: &ClientMsg) -> Option<Answer> {
        let tx = match msg {
            ClientMsg::Submit { tx, .. } | ClientMsg::Undo { tx, .. } | ClientMsg::Redo { tx, .. } => tx.clone(),
            ClientMsg::Join { .. } | ClientMsg::Presence { .. } => return None,
        };
        let resent = self.committed.contains_key(&tx);
        let result = match msg {
            ClientMsg::Submit { command, ids, .. } => self.submit_with_ids(author, &tx, (**command).clone(), *ids),
            ClientMsg::Undo { of, .. } => self.undo(author, &tx, *of),
            ClientMsg::Redo { of, .. } => self.redo(author, &tx, *of),
            ClientMsg::Join { .. } | ClientMsg::Presence { .. } => unreachable!("not a transaction"),
        };
        Some(Answer { tx, result, resent })
    }

    /// What a client that joins with `version` (its last version; `None` the first time) and the
    /// `mark` of it gets after `joined`: the transactions since, or the whole model when
    /// [`Authority::missed`] has no answer.
    pub fn join(&self, version: Option<u64>, mark: Option<&str>) -> ServerMsg {
        match version.and_then(|v| self.missed(v, mark)) {
            Some(transactions) => ServerMsg::Catchup { transactions },
            None => self.snapshot(),
        }
    }

    /// The whole model at the current version (`snapshot`).
    pub fn snapshot(&self) -> ServerMsg {
        let file = base64_encode(&crate::archive::save_with_all_images(self.model()));
        ServerMsg::Snapshot { version: self.version(), file, mark: self.mark(self.version()) }
    }

    /// The mark of `version` (see [`Applied::mark`]), if the log has it.
    pub fn mark(&self, version: u64) -> Option<String> {
        self.editor.logged(version).map(|t| t.mark())
    }

    /// The transactions a client at `version` with the mark `mark` has missed. `None` when it needs
    /// the whole model: the log does not reach back that far, or the client's version is of another
    /// history than this one (the database was put back meanwhile, story 171). A client that sends
    /// no mark (up to 0.4.0) could be either; version 0 is the uploaded file in every history.
    pub fn missed(&self, version: u64, mark: Option<&str>) -> Option<Vec<Applied>> {
        if version > 0 && (mark.is_none() || self.mark(version).as_deref() != mark) {
            return None;
        }
        self.since(version)
    }

    /// The transactions after `version`, if the log still reaches back that far.
    pub fn since(&self, version: u64) -> Option<Vec<Applied>> {
        let log = self.editor.log();
        // A client from before the restart can still have the model with the ids as they were: it gets
        // the whole model.
        if self.repaired || version > self.version() {
            return None;
        }
        let first = log.first().map_or(self.version() + 1, |t| t.seq);
        if version + 1 < first {
            return None;
        }
        Some(log.iter().filter(|t| t.seq > version).map(Applied::from).collect())
    }

    /// A transaction already committed under `tx`, as it was answered.
    /// Was `tx` committed? Then sending it again gets the same answer, whatever holds for new ones.
    pub fn knows(&self, tx: &str) -> bool {
        self.committed.contains_key(tx)
    }

    fn resent(&self, tx: &str) -> Option<Applied> {
        let version = *self.committed.get(tx)?;
        self.editor.log().iter().find(|t| t.seq == version).map(Applied::from)
    }

    /// The transaction just committed, logged under the client's id `tx`.
    fn committed_as(&mut self, tx: &str) -> Applied {
        self.editor.rename_last_transaction(tx);
        self.editor.drop_patch_command(self.version());
        let last = self.editor.log().last().expect("a transaction was committed");
        self.committed.insert(tx.to_string(), last.seq);
        Applied::from(last)
    }
}

impl Authority {
    /// Take over a stored model after a restart (backlog 19.4): `base` is the model at
    /// `base_version` (the latest snapshot), `log` the stored transactions. Those after the base
    /// run again as [`Editor::restore`] runs them (same ids, authors and times); those up to the
    /// base stay in the log as history, so `since` reaches back across the restart. Every logged
    /// transaction id is remembered, so a resend after the restart gets the same answer. As before the
    /// restart there are no undo stacks: a logged undo or redo applies its logged ops.
    pub fn restore(base: Model, base_version: u64, log: &[LoggedTransaction], seed: u64) -> Result<Self, String> {
        let mut editor = Editor::restore_shared(base, base_version, log, seed)?;
        let committed = editor.log().iter().map(|t| (t.id.clone(), t.seq)).collect();
        let repaired = !editor.take_repairs().is_empty();
        Ok(Authority { editor, committed, repaired })
    }
}

/// The server's answer to one transaction message (see [`Authority::handle`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// The client's transaction id.
    pub tx: String,
    /// Committed (and how), or refused.
    pub result: Result<Applied, EditError>,
    /// A transaction committed before and sent again (after a reconnect): answered again, nothing
    /// new happened.
    pub resent: bool,
}

impl Answer {
    /// For the sender: `ack` or `reject`.
    pub fn reply(&self) -> ServerMsg {
        match &self.result {
            Ok(applied) => ServerMsg::Ack { applied: applied.clone() },
            Err(error) => ServerMsg::Reject { tx: self.tx.clone(), error: error.clone() },
        }
    }

    /// For everyone else on the model: `applied`, if something new was committed.
    pub fn broadcast(&self) -> Option<ServerMsg> {
        match &self.result {
            Ok(applied) if !self.resent => Some(ServerMsg::Applied { applied: applied.clone() }),
            _ => None,
        }
    }
}
