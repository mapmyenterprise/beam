//! The client's side of live collaboration (backlog 19.1 and 19.6; docs/collaboration-concept.md
//! §3.3, §3.6 and §6; the state machine is in docs/architecture/collaboration-client.md).
//!
//! The client keeps its [`Editor`]'s model at the server's **confirmed** version plus its own
//! **pending** transactions on top, in the editor's log: the confirmed part as the server committed
//! it, then one entry per pending transaction.
//!
//! - A local edit runs at once (optimistic) like any other edit; [`SyncClient::flush`] then finds
//!   it in the log and queues it as a `submit` with the command and the id generator state it ran
//!   with (the editor is in collaboration mode: each command its own id stream).
//! - Someone else's transaction (`applied`): the pending transactions are rolled back (their
//!   inverses), the server's ops applied, the pending commands run again on top with their first
//!   id generator state, so the ids the UI shows stay (rebase). One that fails now is dropped and
//!   reported ([`NoticeKind::Discarded`]: "Your move of 'Order' was discarded: deleted by Anna").
//! - `ack`: the oldest pending transaction is confirmed; its local ops normally equal the
//!   server's, otherwise the server's replace them (with a rebase of the rest).
//! - `reject`: that transaction is rolled back, the rest rebased, the reason reported.
//! - `snapshot` / `catchup` on (re)join; after a reconnect the pending transactions are sent again
//!   with their transaction ids, so the server answers what it already has instead of applying it
//!   twice.
//! - Undo and redo are per user: they revert the user's own transactions against the current model
//!   ([`Editor::revert`], the same code the server runs) and are sent as `undo` / `redo`.
//! - A restore from the history (24c) names a version. When that is an own change still pending,
//!   its version can move with a rebase: the client follows the change by its transaction id and
//!   sends the restore after that change's ack, with the server's version number.
//!
//! No model is copied per message: rollback, server ops and re-runs are ops on the one model.

use std::collections::{HashSet, VecDeque};

use serde::Serialize;

use super::{Applied, ClientMsg, ServerMsg, PROTOCOL};
use crate::edit::{ChangeInfo, Command, EditError, Editor, History, TxKind};

/// The connection as the user sees it (concept §3.6: synced, syncing, offline).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SyncStatus {
    /// Not connected: edits are kept and sent after the next join.
    Offline,
    /// `join` sent; waiting for the model (`snapshot`) or what was missed (`catchup`).
    Joining,
    /// Connected; every own change is confirmed.
    Synced,
    /// Connected; own changes wait for the server.
    Syncing,
    /// The model no longer follows the server (a message was lost, or the server's ops did not
    /// apply here): reconnect; the next `join` asks for what is needed.
    Resync,
}

/// Where the client is (`SyncClient::state`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SyncState {
    pub status: SyncStatus,
    /// The server version the model is confirmed at.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub version: u64,
    /// Own changes the server has not confirmed yet.
    pub pending: usize,
}

/// What a [`Notice`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum NoticeKind {
    /// An own change could not run again after someone else's change and was dropped.
    Discarded,
    /// The server refused an own change.
    Rejected,
    /// An undo could not be done ("Can't undo Move: 'Order' was deleted by Bob").
    UndoSkipped,
    RedoSkipped,
    /// A change that is not a command, so it cannot be shared. Taken back. (No edit does that: a
    /// safety net.)
    Unsupported,
    /// An import, a merge or a script run, or its undo or redo, was shared without some objects
    /// (`leftOut`): they, or what they need, were deleted meanwhile.
    Partial,
}

/// Something the user should be told about one of their own changes. Plain data: the UI words it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Notice {
    pub kind: NoticeKind,
    /// The own transaction it is about (for an undo or redo that was skipped: the one it targeted).
    pub tx: String,
    /// Its undo label (`Move`, `Rename`, `New Business Actor`, …).
    pub label: String,
    /// Why.
    pub error: EditError,
    /// The name of the object the error names, if known (`Order`).
    pub subject: Option<String>,
    /// The user id of whoever deleted that object, if it is gone and that is known.
    pub by: Option<String>,
    /// How many objects a `partial` change left out.
    pub left_out: usize,
}

/// What a message (or a look at the local edits) did, for the UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SyncReport {
    /// What changed in the model, as one event for the change listeners (`seq` is the model's
    /// version afterwards, `touched` everything rolled back, applied or run again). `None` when
    /// the model did not change, or with `reload`.
    pub change: Option<ChangeInfo>,
    /// The whole model was replaced (a snapshot): show everything again.
    pub reload: bool,
    /// Messages for the server, in order, as JSON text (send them as they are).
    pub send: Vec<String>,
    pub notices: Vec<Notice>,
    pub status: SyncState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Offline,
    Joining,
    Online,
    Resync,
}

#[derive(Debug, Clone)]
enum Action {
    Command(Box<Command>),
    /// Undo of the own transaction with this id.
    Undo(String),
    /// Redo: undo of the own undo with this id.
    Redo(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Local {
    /// In the model, logged after the confirmed transactions (in queue order).
    Applied,
    /// Could not run here; kept until the server answers. `told`: the user had a notice.
    Failed { told: bool },
}

#[derive(Debug, Clone)]
struct Pending {
    tx: String,
    action: Action,
    /// The id generator state the command first ran with.
    ids: u64,
    /// A restore (24c) of an own change that is not confirmed yet: that change's transaction id.
    /// Its version is written into the command once the server has given it one.
    restores: Option<String>,
    label: String,
    /// How many objects a patch (or its undo or redo) left out when it last ran here.
    left_out: usize,
    /// Sent on the current connection.
    sent: bool,
    state: Local,
}

/// The client's sync state for one model; the model itself is in the [`Editor`] passed to each
/// call (see the module documentation).
pub struct SyncClient {
    /// The server version the confirmed part of the log ends at.
    confirmed: u64,
    /// Its mark ([`Applied::mark`]), which the next `join` sends; `None` at version 0 and when the
    /// server did not say.
    mark: Option<String>,
    /// Own transactions not confirmed yet, oldest first.
    pending: VecDeque<Pending>,
    /// The editor's version the client last accounted for: later log entries are new local edits.
    known: u64,
    /// Per-user undo: own transactions (by id), newest last; redo: own undos.
    undo: Vec<String>,
    redo: Vec<String>,
    link: Link,
    /// The model is the server's (a snapshot arrived, or it was given at a version).
    loaded: bool,
    /// The next join asks for the whole model.
    need_snapshot: bool,
    notices: Vec<Notice>,
    /// Acks whose ops differed from the local ones (determinism check in the tests).
    replaced: u64,
}

impl SyncClient {
    /// Collaborate on `editor`'s model: the editor goes into collaboration mode with id streams
    /// from `seed` (crypto-random). `version`: the server version the model already is at (it
    /// came from the server, e.g. in tests); `None` = a placeholder until the first snapshot.
    pub fn new(editor: &mut Editor, seed: u64, version: Option<u64>) -> SyncClient {
        editor.set_collaborative(seed);
        let confirmed = version.unwrap_or_else(|| editor.version());
        if version.is_some_and(|v| v != editor.version()) {
            editor.reset(editor.model().clone(), confirmed);
        }
        SyncClient {
            confirmed,
            mark: None,
            pending: VecDeque::new(),
            known: editor.version(),
            undo: Vec::new(),
            redo: Vec::new(),
            link: Link::Offline,
            loaded: version.is_some(),
            need_snapshot: false,
            notices: Vec::new(),
            replaced: 0,
        }
    }

    pub fn state(&self) -> SyncState {
        let status = match self.link {
            Link::Offline => SyncStatus::Offline,
            Link::Joining => SyncStatus::Joining,
            Link::Resync => SyncStatus::Resync,
            Link::Online if self.pending.is_empty() => SyncStatus::Synced,
            Link::Online => SyncStatus::Syncing,
        };
        SyncState { status, version: self.confirmed, pending: self.pending.len() }
    }

    /// How many acks carried other ops than the ones applied here (should stay 0: both sides run
    /// the same code on the same model with the same ids).
    #[doc(hidden)]
    pub fn replaced_acks(&self) -> u64 {
        self.replaced
    }

    /// The `join` message for `model` on a new connection: with the confirmed version when the
    /// model is the server's (the server answers with `catchup`), without it the first time or
    /// after the model went wrong (`snapshot`). Pending changes are sent again once the answer
    /// is in.
    pub fn join(&mut self, model: &str) -> String {
        self.link = Link::Joining;
        for p in &mut self.pending {
            p.sent = false;
        }
        let version = (self.loaded && !self.need_snapshot).then_some(self.confirmed);
        let mark = version.and(self.mark.clone());
        json(&ClientMsg::Join { model: model.to_string(), protocol: PROTOCOL, version, mark })
    }

    /// The connection is gone: edits wait; everything unconfirmed is sent again after the next join.
    pub fn disconnected(&mut self) {
        if self.link != Link::Resync {
            self.link = Link::Offline;
        }
        for p in &mut self.pending {
            p.sent = false;
        }
    }

    /// Look for new local edits (call after each one): they are queued and, when connected, in
    /// `send`. Changes that cannot be shared are taken back (`Unsupported`, with `change`).
    pub fn flush(&mut self, editor: &mut Editor) -> SyncReport {
        let mut t = Touched::default();
        self.adopt(editor, &mut t);
        self.report(editor, t)
    }

    /// Take a message from the server.
    pub fn receive(&mut self, editor: &mut Editor, msg: ServerMsg) -> SyncReport {
        let mut t = Touched::default();
        self.adopt(editor, &mut t);
        let following = matches!(self.link, Link::Online | Link::Joining);
        match msg {
            ServerMsg::Joined { you, max_message, .. } => {
                editor.set_author(&you.user);
                editor.set_message_limit(max_message);
            }
            ServerMsg::Snapshot { version, file, mark } => self.snapshot(editor, version, &file, mark, &mut t),
            ServerMsg::Catchup { transactions } if following => {
                self.catchup(editor, transactions, &mut t);
                if self.link == Link::Joining {
                    self.link = Link::Online;
                }
            }
            ServerMsg::Ack { applied } | ServerMsg::Applied { applied } if following => self.committed(editor, applied, &mut t),
            ServerMsg::Reject { tx, error } if following => self.rejected(editor, &tx, error, &mut t),
            ServerMsg::Refused { .. } => self.link = Link::Offline,
            _ => {}
        }
        self.report(editor, t)
    }

    /// Undo the user's own newest change that is still undoable: reverted here at once and sent
    /// as `undo`. Its label, or `None` (nothing to undo, or skipped with a notice).
    pub fn undo(&mut self, editor: &mut Editor) -> Option<String> {
        self.adopt(editor, &mut Touched::default());
        let of = self.undo.pop()?;
        self.revert_own(editor, of, TxKind::Undo)
    }

    /// Undo the user's own change at version `seq`, also one that was not made in this client: by
    /// another program with the user's access token (story 65), or in another window. Its label, or
    /// `None` (it is not the user's or cannot be undone, or skipped with a notice).
    pub fn undo_version(&mut self, editor: &mut Editor, seq: u64) -> Option<String> {
        self.adopt(editor, &mut Touched::default());
        let of = editor.logged(seq).filter(|_| editor.can_undo_whole(seq))?.id.clone();
        self.undo.retain(|tx| *tx != of);
        self.revert_own(editor, of, TxKind::Undo)
    }

    /// Redo the user's own newest undo.
    pub fn redo(&mut self, editor: &mut Editor) -> Option<String> {
        self.adopt(editor, &mut Touched::default());
        let of = self.redo.pop()?;
        self.revert_own(editor, of, TxKind::Redo)
    }

    /// The labels for the Undo and Redo menu items (per user); never dirty (the server stores).
    pub fn history(&self, editor: &Editor) -> History {
        let label = |tx: Option<&String>| tx.and_then(|tx| editor.seq_of(tx)).and_then(|s| editor.logged(s)).map(|t| t.label.clone());
        History { undo: label(self.undo.last()), redo: label(self.redo.last()), dirty: false }
    }

    // ── internals ──

    /// New log entries since the client last looked are own edits: queue the commands; take back
    /// anything that is not a command or too large for the server (with everything after it).
    fn adopt(&mut self, editor: &mut Editor, t: &mut Touched) {
        while self.known < editor.version() {
            let seq = self.known + 1;
            let Some(tx) = editor.logged(seq) else { break };
            let refused = tx.command.as_ref().and_then(|c| editor.check_size(c).err());
            if let (TxKind::Do | TxKind::Replace, Some(command), None) = (tx.kind, &tx.command, &refused) {
                let unconfirmed = tx.restores.filter(|v| *v > self.confirmed);
                let p = Pending {
                    tx: tx.id.clone(),
                    action: Action::Command(command.clone()),
                    ids: tx.ids,
                    restores: unconfirmed.and_then(|v| editor.logged(v)).map(|t| t.id.clone()),
                    label: tx.label.clone(),
                    left_out: editor.left_out(seq),
                    sent: false,
                    state: Local::Applied,
                };
                self.undo.push(p.tx.clone());
                self.redo.clear();
                self.pending.push_back(p);
                self.known = seq;
                continue;
            }
            let model_id = editor.model().common.id.clone();
            while editor.version() >= seq {
                match editor.rollback_last() {
                    Ok(Some(back)) => {
                        t.rolled_back(back.change(&model_id));
                        let (kind, error) = match &refused {
                            Some(e) => (NoticeKind::Rejected, e.clone()),
                            None => (NoticeKind::Unsupported, EditError::Empty),
                        };
                        self.notices.push(Notice { kind, tx: back.id, label: back.label, error, subject: None, by: None, left_out: 0 });
                    }
                    _ => {
                        self.lost(true);
                        break;
                    }
                }
            }
            self.known = editor.version();
            break;
        }
    }

    /// A transaction the server committed (`ack`, `applied`).
    fn committed(&mut self, editor: &mut Editor, a: Applied, t: &mut Touched) {
        self.settle_restores(&a);
        if a.version <= self.confirmed {
            // Already in the model (a resend answered again, or a snapshot that holds it).
            if self.position(&a.tx).is_some() {
                self.rebase(editor, Vec::new(), vec![a.tx], t);
            }
            return;
        }
        if a.version != self.confirmed + 1 {
            return self.lost(false);
        }
        if self.pending.front().is_some_and(|p| p.tx == a.tx && p.state == Local::Applied) {
            if editor.logged(a.version).is_some_and(|l| l.ops == a.ops) {
                // As predicted: the pending transaction is confirmed in place.
                self.mark = Some(a.mark());
                let l = editor.logged_mut(a.version).expect("checked above");
                (l.author, l.time, l.kind, l.of, l.restores) = (a.author, a.time, a.kind, a.of, a.restores);
                editor.drop_patch_command(a.version);
                self.confirmed = a.version;
                self.tell_partial(&a.tx);
                self.pending.pop_front();
                return;
            }
            self.replaced += 1;
        }
        let tx = a.tx.clone();
        self.tell_partial(&tx);
        self.rebase(editor, vec![a], vec![tx], t);
    }

    /// The transactions missed while away, oldest first: applied in one rebase.
    fn catchup(&mut self, editor: &mut Editor, transactions: Vec<Applied>, t: &mut Touched) {
        let mut next = self.confirmed;
        let mut batch = Vec::new();
        let mut done = Vec::new();
        for a in transactions {
            self.settle_restores(&a);
            if a.version > next + 1 {
                return self.lost(false);
            }
            if a.version == next + 1 {
                next = a.version;
                self.tell_partial(&a.tx);
                done.push(a.tx.clone());
                batch.push(a);
            } else if self.position(&a.tx).is_some() {
                done.push(a.tx);
            }
        }
        if !batch.is_empty() || done.iter().any(|tx| self.position(tx).is_some()) {
            self.rebase(editor, batch, done, t);
        }
    }

    /// `a` has its version from the server now: pending restores of it name that version.
    fn settle_restores(&mut self, a: &Applied) {
        for p in self.pending.iter_mut().filter(|p| p.restores.as_deref() == Some(a.tx.as_str())) {
            if let Action::Command(command) = &mut p.action {
                **command = restoring(command, a.version);
            }
            p.restores = None;
        }
    }

    /// The server refused an own transaction.
    fn rejected(&mut self, editor: &mut Editor, tx: &str, error: EditError, t: &mut Touched) {
        let Some(i) = self.position(tx) else { return };
        let p = self.pending[i].clone();
        self.forget(&p.tx);
        if p.state == Local::Applied {
            self.rebase(editor, Vec::new(), vec![p.tx.clone()], t);
        } else {
            self.pending.remove(i);
        }
        // Described on the model without it (the name as it is again, not as the change set it).
        if p.state != (Local::Failed { told: true }) {
            self.tell(editor, NoticeKind::Rejected, &p.tx, &p.label, error, None);
        }
    }

    /// Roll the applied pending transactions back, apply `committed` (the server's, in order), take
    /// the pending transactions named in `done` out (confirmed or refused), and run the others
    /// again on top. One that fails is reported and dropped (kept as failed until the server
    /// answers, if it was sent).
    fn rebase(&mut self, editor: &mut Editor, committed: Vec<Applied>, done: Vec<String>, t: &mut Touched) {
        let model_id = editor.model().common.id.clone();
        for _ in 0..self.pending.iter().filter(|p| p.state == Local::Applied).count() {
            match editor.rollback_last() {
                Ok(Some(back)) => t.rolled_back(back.change(&model_id)),
                _ => return self.lost(true),
            }
        }
        let by = committed.iter().rev().map(|a| a.author.clone()).find(|a| !a.is_empty());
        for a in committed {
            let mark = a.mark();
            match editor.apply_committed(a.logged()) {
                Ok(applied) => t.server(applied.change(&model_id)),
                Err(_) => {
                    self.known = editor.version();
                    return self.lost(true);
                }
            }
            (self.confirmed, self.mark) = (a.version, Some(mark));
        }
        self.pending.retain(|p| !done.contains(&p.tx));
        for mut p in std::mem::take(&mut self.pending) {
            if p.state != Local::Applied {
                self.pending.push_back(p);
                continue;
            }
            match self.rerun(editor, &mut p) {
                Ok(()) => {
                    t.ran(editor.log().last().expect("just ran").change(&model_id));
                    self.pending.push_back(p);
                }
                Err(error) => {
                    self.tell(editor, NoticeKind::Discarded, &p.tx, &p.label, error, by.clone());
                    self.forget(&p.tx);
                    if p.sent {
                        p.state = Local::Failed { told: true };
                        self.pending.push_back(p);
                    }
                }
            }
        }
        self.known = editor.version();
    }

    /// The whole model from the server: own pending transactions run again on it (any of them may
    /// be in it already; they are sent again and the server's answer settles it).
    fn snapshot(&mut self, editor: &mut Editor, version: u64, file: &str, mark: Option<String>, t: &mut Touched) {
        let model = super::base64_decode(file).and_then(|bytes| crate::archive::load(&bytes).map_err(|e| e.to_string()));
        let Ok(model) = model else { return self.lost(true) };
        editor.reset(model, version);
        t.reload = true;
        (self.confirmed, self.mark, self.loaded, self.need_snapshot, self.link) = (version, mark, true, false, Link::Online);
        for mut p in std::mem::take(&mut self.pending) {
            p.sent = false;
            // The version a restore names may be another change now (the server's database was put
            // back): it is sent as the change it makes, without the mark "restored in version N".
            if let (Action::Command(command), None) = (&mut p.action, &p.restores) {
                if let Command::Restore { command: inner, .. } = &**command {
                    *command = inner.clone();
                }
            }
            p.state = if self.rerun(editor, &mut p).is_ok() { Local::Applied } else { Local::Failed { told: false } };
            self.pending.push_back(p);
        }
        // The own history before the snapshot is gone with the log.
        self.undo.retain(|tx| editor.seq_of(tx).is_some());
        self.redo.retain(|tx| editor.seq_of(tx).is_some());
        self.known = editor.version();
    }

    /// Run a pending transaction again, logged under its own id.
    fn rerun(&self, editor: &mut Editor, p: &mut Pending) -> Result<(), EditError> {
        match &p.action {
            Action::Command(command) => {
                let command = match &p.restores {
                    // The change it sets back may have another version now.
                    Some(tx) => restoring(command, editor.seq_of(tx).ok_or_else(change_gone)?),
                    None => (**command).clone(),
                };
                editor.execute_with_ids(command, p.ids)?;
            }
            Action::Undo(of) | Action::Redo(of) => {
                let kind = if matches!(p.action, Action::Undo(_)) { TxKind::Undo } else { TxKind::Redo };
                let seq = editor.seq_of(of).ok_or(EditError::Empty)?;
                editor.revert(seq, kind)?;
            }
        }
        editor.rename_last_transaction(&p.tx);
        p.left_out = editor.left_out(editor.version());
        Ok(())
    }

    /// Undo or redo own transaction `of` here and queue it.
    fn revert_own(&mut self, editor: &mut Editor, of: String, kind: TxKind) -> Option<String> {
        let target = editor.seq_of(&of);
        let label = target.and_then(|s| editor.logged(s)).map(|t| t.label.clone()).unwrap_or_default();
        match target.ok_or(EditError::Empty).and_then(|seq| editor.revert(seq, kind)) {
            Ok(()) => {
                let tx = editor.log().last().expect("just reverted").id.clone();
                let action = if kind == TxKind::Undo { Action::Undo(of) } else { Action::Redo(of) };
                if kind == TxKind::Undo {
                    self.redo.push(tx.clone());
                } else {
                    self.undo.push(tx.clone());
                }
                let left_out = editor.left_out(editor.version());
                self.pending.push_back(Pending { tx, action, ids: 0, restores: None, label: label.clone(), left_out, sent: false, state: Local::Applied });
                self.known = editor.version();
                Some(label)
            }
            Err(error) => {
                let notice = if kind == TxKind::Undo { NoticeKind::UndoSkipped } else { NoticeKind::RedoSkipped };
                self.tell(editor, notice, &of, &label, error, None);
                None
            }
        }
    }

    /// The server committed own transaction `tx`: say so if it left something out. Told now and not
    /// earlier, because until then every change by someone else can still change the number.
    fn tell_partial(&mut self, tx: &str) {
        let Some(p) = self.pending.iter().find(|p| p.tx == tx && p.state == Local::Applied && p.left_out > 0) else { return };
        let (tx, label, left_out) = (p.tx.clone(), p.label.clone(), p.left_out);
        self.notices.push(Notice { kind: NoticeKind::Partial, tx, label, error: EditError::Empty, subject: None, by: None, left_out });
    }

    /// The model went wrong or a message is missing: stop following until the next join, which
    /// asks for the whole model if `snapshot`, else for what was missed.
    fn lost(&mut self, snapshot: bool) {
        self.link = Link::Resync;
        self.need_snapshot |= snapshot;
    }

    fn position(&self, tx: &str) -> Option<usize> {
        self.pending.iter().position(|p| p.tx == tx)
    }

    /// Off the undo and redo stacks (a change that was dropped or refused).
    fn forget(&mut self, tx: &str) {
        self.undo.retain(|t| t != tx);
        self.redo.retain(|t| t != tx);
    }

    fn tell(&mut self, editor: &Editor, kind: NoticeKind, tx: &str, label: &str, error: EditError, by: Option<String>) {
        let id = match &error {
            EditError::NotFound { id }
            | EditError::InvalidParent { id }
            | EditError::NotRenamable { id }
            | EditError::Changed { id }
            | EditError::Circle { id }
            | EditError::DuplicateId { id } => Some(id.clone()),
            _ => None,
        };
        let (subject, removed_by) = id.map(|id| editor.describe(&id)).unwrap_or_default();
        self.notices.push(Notice { kind, tx: tx.to_string(), label: label.to_string(), error, subject, by: removed_by.or(by), left_out: 0 });
    }

    fn report(&mut self, editor: &Editor, t: Touched) -> SyncReport {
        let send = self.outbox(editor);
        let reload = t.reload;
        let change = if reload { None } else { t.change(editor.version()) };
        SyncReport { change, reload, send, notices: std::mem::take(&mut self.notices), status: self.state() }
    }

    /// The pending transactions not sent on this connection yet, in order. An undo or redo waits
    /// until the transaction it reverts is confirmed (the message names its version), and so does
    /// a restore of an own change.
    fn outbox(&mut self, editor: &Editor) -> Vec<String> {
        let mut out = Vec::new();
        if self.link != Link::Online {
            return out;
        }
        let mut i = 0;
        while i < self.pending.len() {
            let p = &self.pending[i];
            if p.sent {
                i += 1;
                continue;
            }
            if let Some(of) = &p.restores {
                if self.position(of).is_some() {
                    break;
                }
                // The change it sets back was dropped or refused, so it does not run here either.
                let p = self.pending.remove(i).expect("in the queue");
                self.forget(&p.tx);
                if p.state != (Local::Failed { told: true }) {
                    self.tell(editor, NoticeKind::Discarded, &p.tx, &p.label, change_gone(), None);
                }
                continue;
            }
            let (tx, base) = (p.tx.clone(), self.confirmed);
            let msg = match &p.action {
                Action::Command(command) => ClientMsg::Submit { tx, base, command: command.clone(), ids: Some(p.ids) },
                Action::Undo(of) | Action::Redo(of) => match editor.seq_of(of) {
                    Some(seq) if seq <= self.confirmed && matches!(p.action, Action::Undo(_)) => ClientMsg::Undo { tx, base, of: seq },
                    Some(seq) if seq <= self.confirmed => ClientMsg::Redo { tx, base, of: seq },
                    Some(_) => break,
                    None => {
                        // What it reverts is gone (dropped, or before a snapshot): nothing to send.
                        let p = self.pending.remove(i).expect("in the queue");
                        if p.state != (Local::Failed { told: true }) {
                            if let Action::Undo(of) | Action::Redo(of) = &p.action {
                                let kind = if matches!(p.action, Action::Undo(_)) { NoticeKind::UndoSkipped } else { NoticeKind::RedoSkipped };
                                self.tell(editor, kind, of, &p.label, EditError::NotUndoable { seq: 0 }, None);
                            }
                        }
                        continue;
                    }
                },
            };
            out.push(json(&msg));
            self.pending[i].sent = true;
            i += 1;
        }
        out
    }
}

/// The restore `command` naming version `version` (any other command as it is).
fn restoring(command: &Command, version: u64) -> Command {
    match command {
        Command::Restore { command, .. } => Command::Restore { reverts: version, command: command.clone() },
        other => other.clone(),
    }
}

/// A restore whose change never became a version of the model.
fn change_gone() -> EditError {
    EditError::InvalidRestore { reason: "the change it sets back was discarded".into() }
}

fn json(msg: &ClientMsg) -> String {
    serde_json::to_string(msg).expect("client message to JSON")
}

/// What one call changed, merged into one change event.
#[derive(Default)]
struct Touched {
    ids: Vec<String>,
    seen: HashSet<String>,
    /// `ChangeInfo::rows` of all of them, and the flags.
    rows: Vec<String>,
    seen_rows: HashSet<String>,
    rules: bool,
    keys: bool,
    texts: bool,
    /// Kind and label of the event: the server's transaction if there is one, else the first
    /// rollback (as an undo) or re-run.
    head: Option<(TxKind, String)>,
    server: bool,
    reload: bool,
}

impl Touched {
    fn add(&mut self, c: ChangeInfo) {
        for id in c.touched {
            if self.seen.insert(id.clone()) {
                self.ids.push(id);
            }
        }
        for id in c.rows {
            if self.seen_rows.insert(id.clone()) {
                self.rows.push(id);
            }
        }
        self.rules |= c.rules;
        self.keys |= c.keys;
        self.texts |= c.texts;
    }

    fn rolled_back(&mut self, c: ChangeInfo) {
        if self.head.is_none() {
            self.head = Some((TxKind::Undo, c.label.clone()));
        }
        self.add(c);
    }

    fn server(&mut self, c: ChangeInfo) {
        if !self.server {
            self.head = Some((c.kind, c.label.clone()));
            self.server = true;
        }
        self.add(c);
    }

    fn ran(&mut self, c: ChangeInfo) {
        if self.head.is_none() {
            self.head = Some((c.kind, c.label.clone()));
        }
        self.add(c);
    }

    fn change(self, version: u64) -> Option<ChangeInfo> {
        let (kind, label) = self.head?;
        Some(ChangeInfo { seq: version, kind, label, touched: self.ids, rows: self.rows, rules: self.rules, keys: self.keys, texts: self.texts })
    }
}
