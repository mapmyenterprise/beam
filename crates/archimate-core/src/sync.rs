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
//! JSON like commands and ops: `{ "type": "submit", "tx": "…", … }`, fields in camelCase.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::edit::{Command, EditError, Editor, LoggedTransaction, Op};
use crate::model::Model;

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
    },
    /// A command the client built on server version `base`; `tx` is its own id for it (`tx-…`,
    /// unique), kept when it is resent.
    Submit {
        tx: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        base: u64,
        command: Box<Command>,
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
}

impl From<&LoggedTransaction> for Applied {
    fn from(t: &LoggedTransaction) -> Self {
        Applied { version: t.seq, tx: t.id.clone(), author: t.author.clone(), time: t.time, label: t.label.clone(), ops: t.ops.clone() }
    }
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
    },
    /// The whole model at `version`: base64 of the file as `archive::save_with_all_images`
    /// writes it (plain XML, or a ZIP when the model has images).
    Snapshot {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        version: u64,
        file: String,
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
}

impl Authority {
    /// Take over `model` at `version` (its stored version; `0` for a new one). `seed` starts the
    /// id generator; ids of commands come from the client's own generator state anyway.
    pub fn new(model: Model, version: u64, seed: u64) -> Self {
        let editor = Editor::restore(model, version, &[], None, seed).expect("an empty log restores");
        Authority { editor, committed: HashMap::new() }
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

    /// Commit `command` for `author` as transaction `tx`. A `tx` committed before returns the
    /// same result again without running anything.
    pub fn submit(&mut self, author: &str, tx: &str, command: Command) -> Result<Applied, EditError> {
        if let Some(applied) = self.resent(tx) {
            return Ok(applied);
        }
        self.editor.set_author(author);
        self.editor.execute(command)?;
        Ok(self.committed_as(tx))
    }

    /// The transactions after `version`, if the log still reaches back that far.
    pub fn since(&self, version: u64) -> Option<Vec<Applied>> {
        let log = self.editor.log();
        if version > self.version() {
            return None;
        }
        let first = log.first().map_or(self.version() + 1, |t| t.seq);
        if version + 1 < first {
            return None;
        }
        Some(log.iter().filter(|t| t.seq > version).map(Applied::from).collect())
    }

    /// A transaction already committed under `tx`, as it was answered.
    fn resent(&self, tx: &str) -> Option<Applied> {
        let version = *self.committed.get(tx)?;
        self.editor.log().iter().find(|t| t.seq == version).map(Applied::from)
    }

    /// The transaction just committed, logged under the client's id `tx`.
    fn committed_as(&mut self, tx: &str) -> Applied {
        self.editor.rename_last_transaction(tx);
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
    /// transaction id is remembered, so a resend after the restart gets the same answer.
    pub fn restore(base: Model, base_version: u64, log: &[LoggedTransaction], seed: u64) -> Result<Self, String> {
        let editor = Editor::restore(base, base_version, log, None, seed)?;
        let committed = editor.log().iter().map(|t| (t.id.clone(), t.seq)).collect();
        Ok(Authority { editor, committed })
    }
}
