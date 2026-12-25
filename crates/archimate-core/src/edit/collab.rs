//! Editing primitives for live collaboration (backlog 19.1 and 19.6; docs/collaboration-concept.md
//! §3.3 and §3.6). The client (`sync::SyncClient`) and the server (`sync::Authority`) build on them.
//!
//! - **Collaboration mode** ([`Editor::set_collaborative`]): every command starts its own id
//!   stream, so a command run again on a changed model (a rebase) creates the same ids as before
//!   and can never reuse ids of the command after it, even if it now creates more. Undo is per
//!   user (`sync`), so the editor keeps no undo stacks of its own.
//! - **Rollback and committed transactions**: a client steps back over its pending transactions
//!   (their inverses), applies what the server committed, and runs its pending commands again.
//! - **Revert** ([`Editor::revert`]): undo or redo of one transaction against the *current* model,
//!   for per-user undo: field changes are set back even if someone changed the field since (as
//!   Figma does), of an object's properties only those the transaction changed; what the transaction created is deleted with Archi's cascade, so what others
//!   attached to it meanwhile goes too; what it deleted comes back only if everything it refers
//!   to still exists. Otherwise the revert is refused with the id that is missing (or that
//!   would end at itself, `edit/circles.rs`). An import or a
//!   script run is reverted as far as possible instead (`edit/patch.rs`, story 144).

use std::sync::Arc;

use super::*;

/// Largest number a JavaScript number holds exactly (2^53 - 1).
const JS_SAFE: u64 = (1 << 53) - 1;

impl IdGen {
    /// A new starting state for one command's id stream; below 2^53, so it travels as a JSON
    /// number without rounding.
    pub(crate) fn fresh_state(&mut self) -> u64 {
        (self.next_u64() & JS_SAFE) | 1
    }
}

impl Editor {
    /// Live collaboration: each command starts its own id stream drawn from `seed` (crypto-random
    /// per client), and the editor keeps no undo and redo stacks (undo is per user, `sync`).
    pub fn set_collaborative(&mut self, seed: u64) {
        // Mixed first (splitmix64): `IdGen::new` keeps the seed as it is but for bit 0, so the
        // seeds 6 and 7 would give two clients the same streams.
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        self.fresh_ids = Some(IdGen::new(z ^ (z >> 31)));
        self.local_undo = false;
        self.undo.clear();
        self.redo.clear();
    }

    pub fn is_collaborative(&self) -> bool {
        self.fresh_ids.is_some()
    }

    /// Keep no undo and redo stacks (a collaboration server: undo is per user there too).
    pub fn without_undo_stacks(&mut self) {
        self.local_undo = false;
        self.undo.clear();
        self.redo.clear();
    }

    /// The logged transaction `seq`, if the log still has it.
    pub fn logged(&self, seq: u64) -> Option<&LoggedTransaction> {
        let first = self.log.first()?.seq;
        let at = usize::try_from(seq.checked_sub(first)?).ok()?;
        self.log.get(at).filter(|t| t.seq == seq)
    }

    pub(crate) fn logged_mut(&mut self, seq: u64) -> Option<&mut LoggedTransaction> {
        let first = self.log.first()?.seq;
        let at = usize::try_from(seq.checked_sub(first)?).ok()?;
        self.log.get_mut(at).filter(|t| t.seq == seq)
    }

    /// The `seq` of the newest logged transaction with id `tx`.
    pub fn seq_of(&self, tx: &str) -> Option<u64> {
        self.log.iter().rev().find(|t| t.id == tx).map(|t| t.seq)
    }

    /// Step back over the newest logged transaction and take it off the log (a client's pending
    /// transaction before a rebase). It must be the last change to the model, so its inverses
    /// apply; if they do not (a bug), nothing changes and the error is returned.
    pub fn rollback_last(&mut self) -> Result<Option<LoggedTransaction>, EditError> {
        let Some(tx) = self.log.pop() else { return Ok(None) };
        match run(&mut self.model, &mut self.index, tx.inverse.iter().rev().cloned().collect()) {
            Ok(_) => Ok(Some(tx)),
            Err(e) => {
                self.log.push(tx);
                Err(e)
            }
        }
    }

    /// Apply and log a transaction someone else committed (the server's ops, as they are). It is
    /// logged with its own metadata as the next version; its inverses are computed here.
    pub fn apply_committed(&mut self, mut tx: LoggedTransaction) -> Result<&LoggedTransaction, EditError> {
        let inverse = run(&mut self.model, &mut self.index, tx.ops.clone())?;
        tx.seq = self.version() + 1;
        tx.inverse = Arc::new(inverse);
        self.log.push(tx);
        Ok(self.log.last().expect("just pushed"))
    }

    /// Start over with `model` at `version` (a snapshot from the server): the log, the stacks and
    /// the index begin again; author, clock and collaboration mode stay.
    pub fn reset(&mut self, mut model: Model, version: u64) {
        nesting::sort_all(&mut model);
        self.index = ModelIndex::build(&model);
        self.model = model;
        self.log.clear();
        self.base_version = version;
        self.undo.clear();
        self.redo.clear();
        self.save_point = Some(0);
        self.saved_version = Some(version);
    }

    /// Undo (`kind` = [`TxKind::Undo`]) or redo ([`TxKind::Redo`]) logged transaction `seq`
    /// against the current model, committed as a new transaction with `of = seq` (see the module
    /// documentation). Refused with `NotUndoable` if the log no longer has it, `NotFound` with the
    /// missing id if something it needs was deleted meanwhile, `Empty` if nothing is left to do.
    pub fn revert(&mut self, seq: u64, kind: TxKind) -> Result<(), EditError> {
        if self.is_patch(seq) {
            return self.revert_patch(seq, kind);
        }
        let t = self.logged(seq).ok_or(EditError::NotUndoable { seq })?;
        let label = t.label.clone();
        // Each with the op it reverts.
        let steps: Vec<(Op, Op)> = t.inverse.iter().cloned().zip(t.ops.iter().cloned()).rev().collect();
        let mut applied = Vec::new();
        let mut inverses = Vec::new();
        let mut result = self.revert_steps(steps, &mut applied, &mut inverses).and_then(|()| self.connections_home(&mut applied, &mut inverses));
        if result.is_ok() && applied.is_empty() {
            result = Err(EditError::Empty);
        }
        if result.is_ok() {
            let at = self.indexed();
            if let Some(id) = applied.iter().find_map(|op| missing_reference(at, op)) {
                result = Err(EditError::NotFound { id });
            }
        }
        result = result.and_then(|()| self.check_circles(&applied));
        if let Err(e) = result {
            for inv in inverses.into_iter().rev() {
                apply(&mut self.model, &mut self.index, inv).expect("rollback of a just-applied op cannot fail");
            }
            return Err(e);
        }
        self.record(&label, kind, Some(seq), applied, Arc::new(inverses));
        Ok(())
    }

    /// Apply the steps of a revert one by one, each computed against the model as it is then.
    fn revert_steps(&mut self, steps: Vec<(Op, Op)>, applied: &mut Vec<Op>, inverses: &mut Vec<Op>) -> Result<(), EditError> {
        for (step, reverted) in steps {
            for op in self.revert_step(step, &reverted)? {
                let inverse = apply(&mut self.model, &mut self.index, op.clone())?;
                applied.push(op);
                inverses.push(inverse);
            }
        }
        Ok(())
    }

    /// A connection that came back belongs to the figure its source is (or is on) now, which can be another one than
    /// before: the connection it starts at got another end meanwhile.
    fn connections_home(&mut self, applied: &mut Vec<Op>, inverses: &mut Vec<Op>) -> Result<(), EditError> {
        let id = |op: &Op| if let Op::InsertConnection { connection, .. } = op { Some(connection.common.id.clone()) } else { None };
        let back: Vec<String> = applied.iter().filter_map(id).collect();
        // Again while something moved: one can start at another of them that comes later.
        for _ in 0..back.len() {
            let before = applied.len();
            for id in &back {
                let at = self.indexed();
                let Some((_, figure, c)) = at.connection(id) else { continue };
                if connection_owner(at, &c.source).is_some_and(|home| home != figure.common.id) {
                    // To the end it has: into the right list, with what starts on it there.
                    let op = Op::MoveConnectionEnd { id: id.clone(), source_end: true, object: c.source.clone(), index: None };
                    inverses.push(apply(&mut self.model, &mut self.index, op.clone())?);
                    applied.push(op);
                }
            }
            if applied.len() == before {
                break;
            }
        }
        Ok(())
    }

    /// The ops for one step back: a removal of something the transaction created becomes the
    /// cascade Archi's delete would do now (nothing if it is gone already); an insert of something
    /// that exists again is skipped; of a property list only what `reverted` changed is set back; every
    /// other op is applied as it is (and fails if its object is gone).
    fn revert_step(&self, op: Op, reverted: &Op) -> Result<Vec<Op>, EditError> {
        let at = self.indexed();
        let exists = |id: &str| at.kind(id).is_some();
        let has_profile = |id: Option<&str>| self.model.common.extra_children.iter().any(|n| n.name == "profile" && n.attr("id") == id);
        Ok(match op {
            Op::SetProperties { id, properties: before } => {
                let now = &at.common(&id).ok_or_else(|| EditError::NotFound { id: id.clone() })?.properties;
                let properties = match reverted {
                    Op::SetProperties { properties: after, .. } => property_merge::revert_properties(&before, after, now),
                    _ => before,
                };
                if properties == *now {
                    Vec::new()
                } else {
                    vec![Op::SetProperties { id, properties }]
                }
            }
            Op::RemoveItem { ref id } => match at.kind(id) {
                None => Vec::new(),
                Some(Kind::Element | Kind::Relationship) => self.model_deletion_ops(std::slice::from_ref(id))?,
                Some(Kind::Diagram) => self.view_deletion_ops(id),
                Some(_) => vec![op],
            },
            Op::RemoveObject { ref id } => match at.object(id) {
                None => Vec::new(),
                Some((d, _)) => view_removal_ops(d, |o| o.common.id == *id, |_| false),
            },
            Op::RemoveConnection { ref id } => match at.connection(id) {
                None => Vec::new(),
                Some((d, _, _)) => view_removal_ops(d, |_| false, |c| c.common.id == *id),
            },
            Op::RemoveFolder { ref id } if !exists(id) => Vec::new(),
            Op::RemoveFolder { ref id } => self.folder_deletion_ops(id)?,
            Op::RemoveProfile { ref id } if !has_profile(Some(id)) => Vec::new(),
            Op::InsertProfile { ref profile, .. } if has_profile(profile.attr("id")) => Vec::new(),
            Op::InsertItem { ref item, .. } if item.id().is_some_and(exists) => Vec::new(),
            Op::InsertObject { ref object, .. } if exists(&object.common.id) => Vec::new(),
            Op::InsertConnection { ref connection, .. } if exists(&connection.common.id) => Vec::new(),
            Op::InsertFolder { ref folder, .. } if exists(&folder.common.id) => Vec::new(),
            _ => vec![op],
        })
    }

    /// For a notice about `id` (an object a command or undo needed): its name, and if it is gone
    /// the author of the newest logged transaction that removed it ("deleted by Anna").
    pub fn describe(&self, id: &str) -> (Option<String>, Option<String>) {
        if self.indexed().kind(id).is_some() {
            return (self.notice_name(id), None);
        }
        for t in self.log.iter().rev() {
            for (i, op) in t.ops.iter().enumerate() {
                let removed = match op {
                    Op::RemoveItem { .. } | Op::RemoveObject { .. } | Op::RemoveConnection { .. } | Op::RemoveFolder { .. } => t.inverse.get(i),
                    _ => None,
                };
                if let Some(name) = removed.and_then(|inv| name_in(inv, id, &t.inverse, self.indexed())) {
                    return (name, Some(t.author.clone()));
                }
            }
        }
        (None, None)
    }

    /// The name of an object in the model; for a figure or connection, the name of the concept it
    /// shows when it has none of its own.
    fn notice_name(&self, id: &str) -> Option<String> {
        let at = self.indexed();
        let own = at.common(id).and_then(|c| c.name.clone()).filter(|n| !n.is_empty());
        own.or_else(|| {
            let concept = match at.kind(id)? {
                Kind::Object => at.object(id)?.1.archimate_element.clone()?,
                Kind::Connection => at.connection(id)?.2.archimate_relationship.clone()?,
                _ => return None,
            };
            at.common(&concept).and_then(|c| c.name.clone()).filter(|n| !n.is_empty())
        })
    }
}

/// If the insert `op` (from a removal's inverse) brings back `id`, its name: `Some(None)` when it
/// has none. A figure or connection without a name of its own is named after its concept, looked
/// up in the model or among the transaction's other re-inserts.
fn name_in(op: &Op, id: &str, inverses: &[Op], at: Indexed) -> Option<Option<String>> {
    let concept_name = |concept: &str| -> Option<String> {
        let removed = inverses.iter().find_map(|inv| match inv {
            Op::InsertItem { item, .. } if item.id() == Some(concept) => match item {
                Item::Element(e) => e.common.name.clone(),
                Item::Relationship(r) => r.common.name.clone(),
                _ => None,
            },
            _ => None,
        });
        removed.or_else(|| at.common(concept).and_then(|c| c.name.clone())).filter(|n| !n.is_empty())
    };
    let named = |own: &Option<String>, concept: Option<&str>| own.clone().filter(|n| !n.is_empty()).or_else(|| concept.and_then(concept_name));
    fn find_object<'a>(list: &'a [DiagramObject], id: &str) -> Option<Result<&'a DiagramObject, &'a Connection>> {
        list.iter().find_map(|o| {
            if o.common.id == id {
                return Some(Ok(o));
            }
            if let Some(c) = o.source_connections.iter().find(|c| c.common.id == id) {
                return Some(Err(c));
            }
            find_object(&o.children, id)
        })
    }
    let in_objects = |list: &[DiagramObject]| {
        find_object(list, id).map(|found| match found {
            Ok(o) => named(&o.common.name, o.archimate_element.as_deref()),
            Err(c) => named(&c.common.name, c.archimate_relationship.as_deref()),
        })
    };
    match op {
        Op::InsertItem { item, .. } => match item {
            Item::Element(e) if e.common.id == id => Some(e.common.name.clone()),
            Item::Relationship(r) if r.common.id == id => Some(r.common.name.clone()),
            Item::Diagram(d) if d.common.id == id => Some(d.common.name.clone()),
            Item::Diagram(d) => in_objects(&d.children),
            _ => None,
        },
        Op::InsertObject { object, .. } => in_objects(std::slice::from_ref(object)),
        Op::InsertConnection { connection, .. } if connection.common.id == id => {
            Some(named(&connection.common.name, connection.archimate_relationship.as_deref()))
        }
        Op::InsertFolder { folder, .. } if folder.common.id == id => Some(folder.common.name.clone()),
        _ => None,
    }
}

/// After a revert: the first id that an object `op` inserted or changed refers to but that does
/// not exist (a relationship's ends, the concept a figure or connection shows, a connection's ends,
/// a view reference). Only objects that still exist are checked.
fn missing_reference(at: Indexed, op: &Op) -> Option<String> {
    let exists = |id: &str| at.kind(id).is_some();
    match op {
        Op::InsertItem { item: Item::Relationship(r), .. } if exists(&r.common.id) => concept_missing(at, &r.source).or_else(|| concept_missing(at, &r.target)),
        Op::InsertItem { item: Item::Diagram(d), .. } if exists(&d.common.id) => objects_missing(at, &d.children),
        Op::InsertObject { object, .. } if exists(&object.common.id) => objects_missing(at, std::slice::from_ref(object)),
        Op::InsertConnection { connection, .. } if exists(&connection.common.id) => connection_missing(at, connection),
        Op::SetEnds { id, source, target } if exists(id) => concept_missing(at, source).or_else(|| concept_missing(at, target)),
        Op::SetConcept { id, concept } if exists(id) => concept_missing(at, concept),
        Op::SetTargetConnections { id, ids } if exists(id) => ids.iter().find(|c| at.kind(c) != Some(Kind::Connection)).cloned(),
        _ => None,
    }
}

fn concept_missing(at: Indexed, id: &str) -> Option<String> {
    (!at.is_concept(id)).then(|| id.to_string())
}

fn objects_missing(at: Indexed, list: &[DiagramObject]) -> Option<String> {
    list.iter().find_map(|o| {
        let element = o.archimate_element.as_deref().and_then(|e| concept_missing(at, e));
        let view = || {
            let model = o.common.extra_attrs.iter().find(|(k, _)| k == "model").map(|(_, v)| v.as_str());
            model.filter(|_| o.kind == "DiagramModelReference").filter(|v| at.kind(v) != Some(Kind::Diagram)).map(str::to_string)
        };
        let targets = || o.target_connections.iter().find(|c| at.kind(c) != Some(Kind::Connection)).cloned();
        element
            .or_else(view)
            .or_else(targets)
            .or_else(|| o.source_connections.iter().find_map(|c| connection_missing(at, c)))
            .or_else(|| objects_missing(at, &o.children))
    })
}

fn connection_missing(at: Indexed, c: &Connection) -> Option<String> {
    let end = |id: &str| (!matches!(at.kind(id), Some(Kind::Object | Kind::Connection))).then(|| id.to_string());
    let relationship = c.archimate_relationship.as_deref().filter(|r| at.kind(r) != Some(Kind::Relationship)).map(str::to_string);
    relationship.or_else(|| end(&c.source)).or_else(|| end(&c.target))
}
