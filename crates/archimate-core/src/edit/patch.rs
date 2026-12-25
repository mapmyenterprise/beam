//! What an import, a merge or a script run changed, as a command (story 144;
//! docs/collaboration-concept.md §3.5 and §3.6).
//!
//! These compute a whole new model. A [`Patch`] is the difference between the model they started
//! from and that result: the ops of the model diff, plus the values before where they are needed to
//! merge. On the model it was made from it does exactly what the ops say. On a model that moved on
//! (a script that ran while its user or others kept working, a rebase, the server) every op is
//! resolved against the model as it is now, the same way on every machine:
//!
//! - what is already there is not inserted again;
//! - a field gets the patch's value, also over a later change (as every command does), but only
//!   the fields the patch really changes;
//! - property lists, kept attributes, kept child nodes (features, specializations) and
//!   `targetConnections` are merged entry by entry;
//! - what targets something deleted meanwhile is left out, and so is an insert that needs something
//!   that is gone, with everything that depends on it;
//! - a removal takes Archi's cascade as it is now: relationships, figures and connections others
//!   attached meanwhile go too. Nothing refers to something missing afterwards.
//!
//! Undo and redo of a patch ([`Editor::revert`]) step its inverses through the same merge, so one
//! object someone deleted meanwhile does not keep a whole import from being undone.
//!
//! A script run is a patch from the start (story 50): the worker it ran in compares its copy with
//! what it started from ([`Editor::changes`]) and sends only that ([`Editor::apply_changes`]).
//!
//! A patch comes from a client or from a script's worker, so it is checked first ([`check`]): only the kinds of ops a diff
//! makes, one object per insert, usable ids, names that do not break the file, no change to the
//! top-level folders' structure or the file version, and no endless nesting.

use std::collections::HashMap;

use super::diff::{connection_shell, folder_shell, gentle_diff, item_shell, object_shell};
use super::*;

mod apply;
mod check;
mod lists;
pub(super) use apply::MAX_DEPTH;
use apply::{Merged, Step, MAX_DEPTH_ALONE};
use check::check;
pub(super) use check::{check_kept, xml_name};
pub(crate) use lists::{entries, Entry};

/// See the module documentation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Patch {
    /// The difference, in order.
    pub ops: Vec<Op>,
    /// How it was before, in the shape of ops: the lists and relationship ends `ops` replace, and
    /// the objects they take out and put in again.
    pub before: Vec<Op>,
}

pub(super) fn invalid(reason: impl Into<String>) -> EditError {
    EditError::InvalidPatch { reason: reason.into() }
}

fn is_insert(op: &Op) -> bool {
    matches!(op, Op::InsertItem { .. } | Op::InsertObject { .. } | Op::InsertConnection { .. } | Op::InsertFolder { .. })
}

/// What an entry of [`Patch::before`] is about: the kind of op and the object.
fn subject(op: &Op) -> Option<(&'static str, &str)> {
    Some(match op {
        Op::InsertItem { item, .. } => ("item", item.id()?),
        Op::InsertObject { object, .. } => ("object", &object.common.id),
        Op::InsertConnection { connection, .. } => ("connection", &connection.common.id),
        Op::InsertFolder { folder, .. } => ("folder", &folder.common.id),
        Op::SetProperties { id, .. } => ("properties", id),
        Op::SetAttrs { id, .. } => ("attrs", id),
        Op::SetExtraChildren { id, .. } => ("children", id),
        Op::SetEnds { id, .. } => ("ends", id),
        _ => return None,
    })
}

/// What `op` replaces or puts in again, as it is in the model at `at`.
fn value_before(at: Indexed, op: &Op) -> Option<Op> {
    let (_, id) = subject(op)?;
    let (parent, id_) = (|| at.parent(id).unwrap_or_default().to_string(), id.to_string());
    Some(match op {
        Op::InsertItem { .. } => Op::InsertItem { folder: parent(), index: None, item: item_shell(at.item(id)?) },
        Op::InsertObject { .. } => Op::InsertObject { parent: parent(), index: None, object: Box::new(object_shell(at.object(id)?.1)) },
        Op::InsertConnection { .. } => {
            Op::InsertConnection { owner: parent(), index: None, target_index: None, connection: Box::new(connection_shell(at.connection(id)?.2)) }
        }
        Op::InsertFolder { .. } => Op::InsertFolder { parent: parent(), index: None, folder: Box::new(folder_shell(at.folder(id)?)) },
        Op::SetProperties { .. } => Op::SetProperties { id: id_, properties: at.common(id)?.properties.clone() },
        Op::SetAttrs { .. } => Op::SetAttrs { id: id_, attrs: at.common(id)?.extra_attrs.clone() },
        Op::SetExtraChildren { .. } => Op::SetExtraChildren { id: id_, children: at.common(id)?.extra_children.clone() },
        Op::SetEnds { .. } => {
            let r = at.relationship(id)?;
            Op::SetEnds { id: id_, source: r.source.clone(), target: r.target.clone() }
        }
        _ => return None,
    })
}

impl Patch {
    /// The difference that turns `base` into `result` (the same model, so the same model id).
    pub fn between(base: &Model, result: &Model) -> Patch {
        Self::indexed(base, ModelIndex::build(base), result)
    }

    fn indexed(base: &Model, index: ModelIndex, result: &Model) -> Patch {
        let ops = gentle_diff(base, index.clone(), result);
        let at = Indexed { model: base, index: &index };
        let before = ops.iter().filter_map(|op| value_before(at, op)).collect();
        Patch { ops, before }
    }

    /// Read what a script's worker sent.
    pub fn from_json(text: &str) -> Result<Patch, EditError> {
        /// Room for well over 100,000 changed objects.
        const MAX_TEXT: usize = 64_000_000;
        if text.len() > MAX_TEXT {
            return Err(invalid(format!("larger than {} MB", MAX_TEXT / 1_000_000)));
        }
        serde_json::from_str(text).map_err(|e| invalid(e.to_string()))
    }

    fn steps(self) -> Vec<Step> {
        let mut before: HashMap<(&'static str, String), Op> = HashMap::new();
        for op in self.before {
            if let Some((what, id)) = subject(&op).map(|(what, id)| (what, id.to_string())) {
                before.entry((what, id)).or_insert(op);
            }
        }
        let known = |op: &Op| subject(op).and_then(|(what, id)| before.get(&(what, id.to_string())).cloned());
        self.ops.into_iter().map(|op| Step { before: known(&op), op }).collect()
    }
}

/// An insert as one insert per object: a container first, then what is in it, so that each part can
/// be there already, or be left out. Any other op as it is.
fn shells(op: &Op) -> Vec<Op> {
    fn folder(parent: &str, index: Option<usize>, f: &Folder, out: &mut Vec<Op>) {
        out.push(Op::InsertFolder { parent: parent.into(), index, folder: Box::new(folder_shell(f)) });
        f.folders.iter().enumerate().for_each(|(i, s)| folder(&f.common.id, Some(i), s, out));
        f.items.iter().enumerate().for_each(|(i, x)| item(&f.common.id, Some(i), x, out));
    }
    fn item(parent: &str, index: Option<usize>, x: &Item, out: &mut Vec<Op>) {
        out.push(Op::InsertItem { folder: parent.into(), index, item: item_shell(x) });
        if let Item::Diagram(d) = x {
            d.children.iter().enumerate().for_each(|(i, o)| object(&d.common.id, Some(i), o, out));
            connections(&d.children, out);
        }
    }
    fn object(parent: &str, index: Option<usize>, o: &DiagramObject, out: &mut Vec<Op>) {
        out.push(Op::InsertObject { parent: parent.into(), index, object: Box::new(object_shell(o)) });
        o.children.iter().enumerate().for_each(|(i, c)| object(&o.common.id, Some(i), c, out));
    }
    fn connections(list: &[DiagramObject], out: &mut Vec<Op>) {
        let mut targets = Vec::new();
        walk_objects(list, &mut |o| {
            targets.extend(targets_of(&o.common.id, &o.target_connections));
            for (i, c) in o.source_connections.iter().enumerate() {
                let connection = Box::new(connection_shell(c));
                out.push(Op::InsertConnection { owner: o.common.id.clone(), index: Some(i), target_index: None, connection });
                targets.extend(targets_of(&c.common.id, &c.target_connections));
            }
        });
        out.extend(targets);
    }
    fn targets_of(id: &str, ids: &[String]) -> Option<Op> {
        (!ids.is_empty()).then(|| Op::SetTargetConnections { id: id.into(), ids: ids.to_vec() })
    }
    let mut out = Vec::new();
    match op {
        Op::InsertFolder { parent, index, folder: f } => folder(parent, *index, f, &mut out),
        Op::InsertItem { folder, index, item: x } => item(folder, *index, x, &mut out),
        Op::InsertObject { parent, index, object: o } => {
            object(parent, *index, o, &mut out);
            connections(std::slice::from_ref(o), &mut out);
        }
        Op::InsertConnection { owner, index, target_index, connection: c } => {
            let connection = Box::new(connection_shell(c));
            out.push(Op::InsertConnection { owner: owner.clone(), index: *index, target_index: *target_index, connection });
            out.extend(targets_of(&c.common.id, &c.target_connections));
        }
        other => out.push(other.clone()),
    }
    out
}

impl Editor {
    fn commit_merged(&mut self, label: &str, merged: Merged) {
        self.finish(label, TxKind::Replace, merged.applied, merged.inverses);
        self.left_out = (self.version(), merged.left_out.len());
    }

    /// Apply a patch someone made (see the module documentation).
    pub(crate) fn cmd_apply_patch(&mut self, label: &str, patch: Patch) -> Result<(), EditError> {
        check(label, &patch)?;
        let merged = self.merge(&patch.steps(), Some(MAX_DEPTH))?;
        self.commit_merged(label, merged);
        Ok(())
    }

    /// How many objects transaction `seq` left out, if it is the newest one here that ran a patch
    /// (or stepped back over one).
    pub fn left_out(&self, seq: u64) -> usize {
        Some(self.left_out).filter(|(of, _)| *of == seq).map_or(0, |(_, n)| n)
    }

    /// The largest message the shared model's server takes, in bytes.
    pub(crate) fn set_message_limit(&mut self, limit: Option<usize>) {
        self.message_limit = limit;
    }

    /// Refuse `command` if its message would be larger than the server takes.
    pub(crate) fn check_size(&self, command: &Command) -> Result<(), EditError> {
        /// Room for the rest of the message (ids, version).
        const ENVELOPE: usize = 512;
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
        let Some(limit) = self.message_limit else { return Ok(()) };
        let mut size = Count(ENVELOPE);
        serde_json::to_writer(&mut size, command).expect("command to JSON");
        if size.0 > limit {
            return Err(EditError::TooLarge { size: size.0, limit });
        }
        Ok(())
    }

    /// What was done in this editor since it took its model over, as a patch; `None`: nothing. (The
    /// copy of the model a script works on.)
    pub fn changes(&self) -> Option<Patch> {
        let base = self.model_at(self.first_version())?;
        Some(Patch::between(&base, &self.model)).filter(|p| !p.ops.is_empty())
    }

    /// Make the changes of a script run, one undo step, on the model as it is now: the script worked
    /// on a copy while its user (and others) kept editing. `model` is the id of the model it started
    /// from. Returns how many objects were left out because they, or what they need, were deleted
    /// meanwhile. A script can send anything, so the patch is checked like one from another client. In
    /// a shared model it is the command [`Command::ApplyPatch`], refused before it changes anything
    /// if it is larger than the server takes.
    pub fn apply_changes(&mut self, label: &str, model: &str, patch: Patch) -> Result<usize, EditError> {
        self.check_same_model(model)?;
        if patch.ops.is_empty() {
            return Ok(0);
        }
        if self.is_collaborative() {
            return self.submit_patch(label, patch);
        }
        check(label, &patch)?;
        let merged = self.merge(&patch.steps(), Some(MAX_DEPTH_ALONE))?;
        self.commit_merged(label, merged);
        Ok(self.left_out(self.version()))
    }

    fn check_same_model(&self, id: &str) -> Result<(), EditError> {
        let own = &self.model.common.id;
        (id == own).then_some(()).ok_or_else(|| EditError::Changed { id: own.clone() })
    }

    /// [`Command::ApplyPatch`], if the server takes a message that large.
    fn submit_patch(&mut self, label: &str, patch: Patch) -> Result<usize, EditError> {
        let command = Command::ApplyPatch { label: label.to_string(), patch };
        self.check_size(&command)?;
        self.execute(command)?;
        Ok(self.left_out(self.version()))
    }

    /// Turn the model into `result` (the same model, so the same model id), one undo step with the
    /// ops of the difference: imports, merges, going back to a release. In a shared model it is the
    /// command [`Command::ApplyPatch`], refused before it changes anything if it is larger than the
    /// server takes. Nothing changed: no step.
    pub fn replace(&mut self, label: &str, mut result: Model) -> Result<(), EditError> {
        // The difference goes by id. Two sound models can merge into one with an id twice: what was
        // there comes first and keeps it.
        ids::repair(&mut result, Keep::First);
        let mut repaired = std::mem::take(&mut result.repaired.0);
        self.check_same_model(&result.common.id)?;
        // Images are not part of the XML, so a model read from XML has none: it keeps those there
        // are (backlog 44). Saving writes only the referenced ones.
        for (path, bytes) in &self.model.images {
            result.images.entry(path.clone()).or_insert_with(|| bytes.clone());
        }
        if self.is_collaborative() {
            let patch = Patch::indexed(&self.model, self.index.clone(), &result);
            if patch.ops.is_empty() {
                return Ok(());
            }
            self.submit_patch(label, patch)?;
        } else {
            let ops = diff::diff_indexed(&self.model, self.index.clone(), &result);
            if ops.is_empty() {
                return Ok(());
            }
            self.trusted(|ed| ed.commit(label, ops))?;
        }
        self.repaired.append(&mut repaired);
        Ok(())
    }

    /// Did a patch make logged transaction `seq`, or is it the undo or redo of one?
    pub(super) fn is_patch(&self, mut seq: u64) -> bool {
        while let Some(t) = self.logged(seq) {
            match (t.kind, t.of) {
                (TxKind::Replace, _) => return true,
                (_, Some(of)) if of < seq => seq = of,
                _ => return false,
            }
        }
        false
    }

    /// [`Editor::revert`] for a patch: its inverses, merged into the model as it is now.
    pub(super) fn revert_patch(&mut self, seq: u64, kind: TxKind) -> Result<(), EditError> {
        let t = self.logged(seq).ok_or(EditError::NotUndoable { seq })?;
        let label = t.label.clone();
        // What the patch put in: for an object it had taken out before, that is how it left it.
        let inserted: HashMap<String, Op> = t
            .ops
            .iter()
            .filter(|op| is_insert(op))
            .flat_map(shells)
            .filter(is_insert)
            .filter_map(|op| subject(&op).map(|(_, id)| id.to_string()).map(|id| (id, op)))
            .collect();
        let mut steps = Vec::new();
        for (inverse, op) in t.inverse.iter().zip(&t.ops).rev() {
            if is_insert(inverse) {
                steps.extend(shells(inverse).into_iter().map(|op| {
                    let before = subject(&op).filter(|_| is_insert(&op)).and_then(|(_, id)| inserted.get(id).cloned());
                    Step { op, before }
                }));
            } else {
                steps.push(Step { op: inverse.clone(), before: Some(op.clone()) });
            }
        }
        let merged = self.merge(&steps, None)?;
        self.record(&label, kind, Some(seq), merged.applied, Arc::new(merged.inverses));
        self.left_out = (self.version(), merged.left_out.len());
        Ok(())
    }
}
