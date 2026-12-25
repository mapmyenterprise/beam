//! Transaction log (backlog 47): every committed change in order, with author, time, the command
//! and the ops it applied. History (24), sync (E8), versioning (E9) and audit build on it.
//!
//! - `seq` numbers the log from 1; the model's version is the `seq` of the last transaction.
//! - Undo and redo are transactions too (`kind`), so the log alone replays the model's states.
//! - A `do` transaction records the id generator's state it started from: executing its command
//!   again on the same model with that state creates the same ids.
//! - The core has no clock (WebAssembly has none): the editor's clock function gives the time,
//!   `0` when none is set.
//! - A restore from the history (24c) is an ordinary `do` transaction: its command is `restore`
//!   (the version whose change it sets back and the command that does it), and `restores`
//!   repeats the version for readers of the log.
//!
//! Exported as JSON with `beamFormat` (docs/DECISIONS.md, "Format versions"). Format 1 grows by
//! optional fields and new command types: a reader skips fields it does not know and takes a
//! missing one as unset. Added within format 1 in 0.3.0: the `restores` field and the `restore`
//! command (no released Beam before 0.3.0 reads logs back).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::*;

/// What a logged transaction did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TxKind {
    /// A command.
    #[default]
    Do,
    /// Undo of transaction `of`.
    Undo,
    /// Redo of transaction `of` (the undo it reverts).
    Redo,
    /// What an import, a merge or a script run changed (its ops are the difference, backlog 49). It
    /// runs again from its ops, not from its command, which only the client that made it in a
    /// shared model has, until the server confirms it (`Command::ApplyPatch`, story 144).
    Replace,
}

/// One committed change. See the module documentation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LoggedTransaction {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    /// Unique id (`tx-…`), e.g. to recognise a transaction a server already has.
    pub id: String,
    /// Milliseconds since 1970 (`0` if the editor has no clock).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub time: i64,
    pub author: String,
    /// The undo label (`Rename`, `New Business Actor`, …).
    pub label: String,
    pub kind: TxKind,
    /// The command (`do` transactions, and a `replace` a shared model's server has not confirmed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Box<Command>>,
    /// Undo and redo: the `seq` of the transaction they step back or forward.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number | undefined"))]
    pub of: Option<u64>,
    /// A restore from the history (24c): the `seq` of the transaction whose change it sets back,
    /// as its `restore` command names it. Optional within `beamFormat` 1 (since 0.3.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number | undefined"))]
    pub restores: Option<u64>,
    /// The id generator's state before the transaction (above 2^53: JavaScript reads it rounded).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ids: u64,
    /// The ops as applied, in order.
    pub ops: Vec<Op>,
    /// Their inverses, in the order they were produced: applied in reverse, they step back.
    /// Shared with the undo stack.
    pub inverse: Arc<Vec<Op>>,
}

/// What one logged transaction changed, for listeners that refresh only that (backlog 48, 54).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ChangeInfo {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    pub kind: TxKind,
    pub label: String,
    /// Ids the transaction inserted, removed or changed, and the containers it inserted into or
    /// removed from (from its ops and their inverses), each once. The model's own id stands for
    /// model-level fields (purpose, specializations, images).
    pub touched: Vec<String>,
    /// Whose model tree rows can look different (`tree::affected` adds the relationships at a
    /// concept among them): folders, concepts and views that were inserted, removed, moved, renamed
    /// or given a feature, with everything inside; and the concepts of the figures and connections
    /// inserted or removed, which a view may now show for the first time or no longer. Each once.
    pub rows: Vec<String>,
    /// The relationships have to be checked against Archi's rules again: concepts were added or
    /// removed, or a relationship has other ends.
    pub rules: bool,
    /// The property keys in use may be others.
    pub keys: bool,
    /// A label expression may give another text: anything but places and sizes changed.
    pub texts: bool,
}

impl Op {
    /// Ids this op inserts, removes or changes, with the container it inserts into.
    fn touched(&self, model_id: &str, out: &mut Vec<String>) {
        let mut add = |id: &str| out.push(id.to_string());
        match self {
            Op::InsertItem { folder, item, .. } => {
                add(folder);
                if let Some(id) = item.id() {
                    add(id);
                }
            }
            Op::InsertObject { parent, object, .. } => {
                add(parent);
                add(&object.common.id);
            }
            Op::MoveObject { id, parent, .. } => {
                add(id);
                add(parent);
            }
            Op::InsertConnection { owner, connection, .. } => {
                add(owner);
                add(&connection.common.id);
                add(&connection.target);
            }
            Op::InsertFolder { parent, folder, .. } => {
                add(parent);
                add(&folder.common.id);
            }
            Op::SetConcept { id, concept } => {
                add(id);
                add(concept);
            }
            Op::MoveConnectionEnd { id, object, .. } => {
                add(id);
                add(object);
            }
            Op::SetEnds { id, source, target } => {
                add(id);
                add(source);
                add(target);
            }
            Op::MoveItem { id, folder: parent, .. } | Op::MoveFolder { id, parent, .. } => {
                add(id);
                add(parent);
            }
            Op::RemoveItem { id }
            | Op::RemoveObject { id }
            | Op::RemoveConnection { id }
            | Op::RemoveFolder { id }
            | Op::SetBounds { id, .. }
            | Op::SetName { id, .. }
            | Op::SetDocumentation { id, .. }
            | Op::SetProperties { id, .. }
            | Op::SetViewpoint { id, .. }
            | Op::SetContent { id, .. }
            | Op::SetBendpoints { id, .. }
            | Op::SetAttr { id, .. }
            | Op::SetFeature { id, .. }
            | Op::SetTargetConnections { id, .. }
            | Op::SetAttrs { id, .. }
            | Op::SetExtraChildren { id, .. } => add(id),
            Op::SetPurpose { .. } | Op::InsertProfile { .. } | Op::RemoveProfile { .. } | Op::SetImage { .. } | Op::SetModelVersion { .. } => add(model_id),
        }
    }
}

/// What the ops of a transaction (and their inverses: what they removed) mean for the model tree and
/// for the checks over the whole model.
#[derive(Default)]
struct Effects<'a> {
    rows: Vec<&'a str>,
    rules: bool,
    keys: bool,
    texts: bool,
}

impl<'a> Effects<'a> {
    fn op(&mut self, op: &'a Op) {
        self.texts |= !matches!(op, Op::SetBounds { .. } | Op::SetBendpoints { .. } | Op::SetTargetConnections { .. });
        match op {
            Op::InsertItem { folder, item, .. } => {
                self.rows.push(folder);
                self.item(item);
            }
            Op::InsertFolder { parent, folder, .. } => {
                self.rows.push(parent);
                self.folder(folder);
            }
            Op::MoveItem { id, folder: parent, .. } | Op::MoveFolder { id, parent, .. } => self.rows.extend([id.as_str(), parent]),
            Op::RemoveItem { id } | Op::RemoveFolder { id } | Op::SetName { id, .. } | Op::SetFeature { id, .. } | Op::SetExtraChildren { id, .. } => {
                self.rows.push(id)
            }
            Op::SetEnds { id, .. } => {
                self.rows.push(id);
                self.rules = true;
            }
            Op::InsertObject { object, .. } => self.object(object),
            Op::InsertConnection { connection, .. } => self.rows.extend(connection.archimate_relationship.as_deref()),
            Op::SetConcept { concept, .. } => self.rows.push(concept),
            Op::SetProperties { .. } => self.keys = true,
            // What a removal took away is in its inverse, an insertion; the rest shows in no row.
            Op::RemoveObject { .. }
            | Op::RemoveConnection { .. }
            | Op::MoveObject { .. }
            | Op::MoveConnectionEnd { .. }
            | Op::SetBounds { .. }
            | Op::SetDocumentation { .. }
            | Op::SetViewpoint { .. }
            | Op::SetContent { .. }
            | Op::SetBendpoints { .. }
            | Op::SetAttr { .. }
            | Op::SetAttrs { .. }
            | Op::SetTargetConnections { .. }
            | Op::SetPurpose { .. }
            | Op::InsertProfile { .. }
            | Op::RemoveProfile { .. }
            | Op::SetImage { .. }
            | Op::SetModelVersion { .. } => {}
        }
    }

    fn folder(&mut self, f: &'a Folder) {
        self.rows.push(&f.common.id);
        self.keys |= !f.common.properties.is_empty();
        f.folders.iter().for_each(|s| self.folder(s));
        f.items.iter().for_each(|i| self.item(i));
    }

    fn item(&mut self, item: &'a Item) {
        self.rows.extend(item.id());
        let common = match item {
            Item::Element(e) => &e.common,
            Item::Relationship(r) => &r.common,
            Item::Diagram(d) => {
                d.children.iter().for_each(|o| self.object(o));
                &d.common
            }
            Item::Other(_) => return,
        };
        self.rules |= !matches!(item, Item::Diagram(_));
        self.keys |= !common.properties.is_empty();
    }

    fn object(&mut self, o: &'a DiagramObject) {
        self.rows.extend(o.archimate_element.as_deref());
        self.rows.extend(o.source_connections.iter().filter_map(|c| c.archimate_relationship.as_deref()));
        o.children.iter().for_each(|c| self.object(c));
    }
}

impl LoggedTransaction {
    pub fn change(&self, model_id: &str) -> ChangeInfo {
        let mut touched = Vec::new();
        let mut effects = Effects::default();
        for op in self.ops.iter().chain(self.inverse.iter()) {
            op.touched(model_id, &mut touched);
            effects.op(op);
        }
        let mut seen = HashSet::new();
        touched.retain(|id| seen.insert(id.clone()));
        let Effects { rows, rules, keys, texts } = effects;
        let mut seen = HashSet::new();
        let rows = rows.into_iter().filter(|id| seen.insert(*id)).map(str::to_string).collect();
        ChangeInfo { seq: self.seq, kind: self.kind, label: self.label.clone(), touched, rows, rules, keys, texts }
    }
}

/// File format of an exported log.
pub const LOG_FORMAT: u32 = 1;
pub const LOG_KIND: &str = "beam-transaction-log";

/// An exported log: the model it belongs to and its transactions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LogFile {
    pub beam_format: u32,
    pub kind: String,
    /// Id of the model.
    pub model: String,
    pub transactions: Vec<LoggedTransaction>,
}

impl LogFile {
    /// Read an exported log; refuses other files and newer formats.
    pub fn from_json(json: &str) -> Result<LogFile, String> {
        let file: LogFile = serde_json::from_str(json).map_err(|e| format!("not a Beam transaction log: {e}"))?;
        if file.kind != LOG_KIND {
            return Err(format!("not a Beam transaction log (kind '{}')", file.kind));
        }
        if file.beam_format > LOG_FORMAT {
            return Err(format!("transaction log format {} is newer than this Beam ({LOG_FORMAT})", file.beam_format));
        }
        Ok(file)
    }
}

/// The model after `log`, from the model the log started on: each transaction's ops in order.
pub fn replay_ops(start: Model, log: &[LoggedTransaction]) -> Result<Model, EditError> {
    let mut model = start;
    let mut index = ModelIndex::build(&model);
    for tx in log {
        run(&mut model, &mut index, tx.ops.clone())?;
    }
    Ok(model)
}

impl IdGen {
    /// The generator's state, to start another generator at the same point.
    pub fn state(&self) -> u64 {
        self.0
    }

    pub fn from_state(state: u64) -> Self {
        IdGen(state)
    }

    fn next_tx_id(&mut self) -> String {
        format!("tx-{:016x}{:016x}", self.next_u64(), self.next_u64())
    }
}

impl Editor {
    /// Every committed change since the editor was created, oldest first.
    pub fn log(&self) -> &[LoggedTransaction] {
        &self.log
    }

    /// The model's version: the `seq` of the last transaction, `0` before any change (the base
    /// version for a restored editor).
    pub fn version(&self) -> u64 {
        self.log.last().map_or(self.base_version, |t| t.seq)
    }

    /// The oldest version [`Editor::model_at`] can give: where the log starts.
    pub fn first_version(&self) -> u64 {
        self.log.first().map_or(self.version(), |t| t.seq - 1)
    }

    /// The version last saved to a file (the version opened counts as saved); `None` when it is not
    /// known, or when the log does not reach back to it.
    pub fn saved_version(&self) -> Option<u64> {
        self.saved_version.filter(|v| (self.first_version()..=self.version()).contains(v))
    }

    /// What changed after `version`, oldest first.
    pub fn changes_since(&self, version: u64) -> Vec<ChangeInfo> {
        self.log.iter().filter(|t| t.seq > version).map(|t| t.change(&self.model.common.id)).collect()
    }

    /// Who the following changes are logged for (a local name until accounts exist).
    pub fn set_author(&mut self, author: &str) {
        self.author = author.to_string();
    }

    /// The clock for the log's times (milliseconds since 1970).
    pub fn set_clock(&mut self, clock: fn() -> i64) {
        self.clock = clock;
    }

    /// The log as a JSON file (`beamFormat` 1).
    pub fn export_log(&self) -> String {
        let file = LogFile { beam_format: LOG_FORMAT, kind: LOG_KIND.into(), model: self.model.common.id.clone(), transactions: self.log.clone() };
        serde_json::to_string_pretty(&file).expect("log to JSON")
    }

    /// Run a log's transactions again on this editor (it must hold the model the log started
    /// on): commands are executed with the id generator state they had, undo and redo step the
    /// same way, replacements apply the same ops. The result has the same model and ids.
    pub fn replay(&mut self, log: &[LoggedTransaction]) -> Result<(), EditError> {
        self.trusted(|ed| ed.run_again(log))
    }

    fn run_again(&mut self, log: &[LoggedTransaction]) -> Result<(), EditError> {
        for tx in log {
            match tx.kind {
                TxKind::Do => {
                    let command = tx.command.clone().ok_or(EditError::Empty)?;
                    self.execute_with_ids(*command, tx.ids)?;
                }
                TxKind::Undo => {
                    self.undo().ok_or(EditError::Empty)?;
                }
                TxKind::Redo => {
                    self.redo().ok_or(EditError::Empty)?;
                }
                TxKind::Replace => {
                    let ops = tx.ops.clone();
                    self.commit(&tx.label, ops)?;
                }
            }
        }
        Ok(())
    }

    /// A working copy after a reload or crash (autosave, backlog 52): `base` is the model at
    /// `base_version`, `log` the transactions after it. They run again as in [`Editor::replay`],
    /// so the model, its log (ids, times and authors included) and the undo and redo stacks come
    /// back. `saved` is the version that was last saved, if any.
    ///
    /// An undo or redo of a transaction before the base (no longer on the restored stacks)
    /// applies its logged ops; whether the model is saved is then unknown, so it counts as unsaved.
    /// New ids come from `seed`: the restored generator could repeat ids that an import used.
    ///
    /// Transactions up to `base_version` are already in the base: they are kept in the log as
    /// history (24) without running again, as far as they reach back without a gap.
    pub fn restore(base: Model, base_version: u64, log: &[LoggedTransaction], saved: Option<u64>, seed: u64) -> Result<Editor, String> {
        Self::restore_with(base, base_version, log, saved, seed, true)
    }

    /// [`Editor::restore`] for a collaboration server: no undo and redo stacks, not even while the
    /// log runs again. A logged undo is one user's and need not step back the newest change, so its
    /// ops are applied as they were logged.
    pub(crate) fn restore_shared(base: Model, base_version: u64, log: &[LoggedTransaction], seed: u64) -> Result<Editor, String> {
        Self::restore_with(base, base_version, log, None, seed, false)
    }

    fn restore_with(base: Model, base_version: u64, log: &[LoggedTransaction], saved: Option<u64>, seed: u64, local_undo: bool) -> Result<Editor, String> {
        let mut ed = Editor::new(base, seed);
        if !local_undo {
            ed.without_undo_stacks();
        }
        ed.base_version = base_version;
        ed.trusting = true;
        ed.save_point = (saved == Some(base_version)).then_some(0);
        ed.saved_version = saved;
        let split = log.partition_point(|t| t.seq <= base_version);
        let (earlier, log) = log.split_at(split);
        let mut seq = base_version;
        let reach = earlier.iter().rev().take_while(|t| {
            let next = t.seq == seq;
            seq = seq.wrapping_sub(1);
            next
        });
        let mut kept: Vec<LoggedTransaction> = reach.cloned().collect();
        kept.reverse();
        ed.log = kept;
        for tx in log {
            let seq = ed.version() + 1;
            if tx.seq != seq {
                return Err(format!("the log continues at {} instead of {seq}", tx.seq));
            }
            let fail = |e: EditError| format!("transaction {seq} ({}): {e}", tx.label);
            match tx.kind {
                TxKind::Do => {
                    let command = tx.command.clone().ok_or_else(|| fail(EditError::Empty))?;
                    ed.execute_with_ids(*command, tx.ids).map_err(fail)?;
                }
                TxKind::Undo if ed.undo.last().map(|t| t.seq) == tx.of => {
                    ed.undo();
                }
                TxKind::Redo if ed.redo.last().map(|t| t.seq) == tx.of => {
                    ed.redo();
                }
                TxKind::Undo | TxKind::Redo => {
                    let inverse = Arc::new(run(&mut ed.model, &mut ed.index, tx.ops.clone()).map_err(fail)?);
                    let seq = ed.record(&tx.label, tx.kind, tx.of, tx.ops.clone(), inverse.clone());
                    if local_undo {
                        let stack = if tx.kind == TxKind::Undo { &mut ed.redo } else { &mut ed.undo };
                        stack.push(Transaction { label: tx.label.clone(), ops: inverse, seq });
                    }
                    ed.save_point = None;
                }
                TxKind::Replace => ed.commit(&tx.label, tx.ops.clone()).map_err(fail)?,
            }
            let last = ed.log.last_mut().filter(|t| t.seq == seq).ok_or_else(|| fail(EditError::Empty))?;
            (last.id, last.time, last.author, last.ids) = (tx.id.clone(), tx.time, tx.author.clone(), tx.ids);
            if saved == Some(seq) {
                ed.mark_saved();
            }
        }
        ed.ids = IdGen::new(seed);
        ed.trusting = false;
        Ok(ed)
    }

    /// Log the last transaction under another id: a collaboration server keeps the client's
    /// transaction id (`sync::Authority`).
    pub(crate) fn rename_last_transaction(&mut self, id: &str) {
        if let Some(last) = self.log.last_mut() {
            last.id = id.to_string();
        }
    }

    /// Forget the command of transaction `seq` if it was a patch: its ops say the same, and that is
    /// how it is kept and runs again (as in a model that is not shared).
    pub(crate) fn drop_patch_command(&mut self, seq: u64) {
        if let Some(t) = self.logged_mut(seq).filter(|t| t.kind == TxKind::Replace) {
            t.command = None;
        }
    }

    /// Record a committed transaction; returns its `seq`.
    pub(super) fn record(&mut self, label: &str, kind: TxKind, of: Option<u64>, ops: Vec<Op>, inverse: Arc<Vec<Op>>) -> u64 {
        let seq = self.version() + 1;
        let (command, ids) = match (kind, self.pending.take()) {
            (TxKind::Do | TxKind::Replace, Some((command, ids))) => (Some(Box::new(command)), ids),
            (_, _) => (None, self.ids.state()),
        };
        // A commit outside `execute` replaces the whole model (imports, merges, scripts).
        let kind = if kind == TxKind::Do && command.is_none() { TxKind::Replace } else { kind };
        let restores = self.restoring.map(|(version, _)| version).filter(|_| kind == TxKind::Do);
        let tx = LoggedTransaction {
            seq,
            id: self.tx_ids.next_tx_id(),
            time: (self.clock)(),
            author: self.author.clone(),
            label: label.to_string(),
            kind,
            command,
            of,
            restores,
            ids,
            ops,
            inverse,
        };
        self.log.push(tx);
        seq
    }
}
