//! Change history per object (backlog 24): who changed what and when, with the value before and
//! after, read from the transaction log (47). Nothing is stored twice: each op names the objects
//! it changes and its inverse holds the value before (`ops[i]` and `inverse[i]` belong together).
//!
//! - An element, relationship or folder shows its own changes; a folder also what was added to
//!   it or removed from it. A view also shows the changes to its figures and connections, those
//!   since deleted included.
//! - A change carries the command that sets the value before again, while the object is there
//!   and holds another value ("restore a value"). The rules (24c; decision 2026-12-22, table in
//!   `docs/backlog/E09-versioning-and-releases.md`): the log is never changed, a restore is a new
//!   ordinary change that names the version it sets back ([`Command::Restore`]); a change
//!   that later ones overwrote says how many, so the user is asked first; one field of a change
//!   to several objects (Arrange, a script run, an import, a paste) is not restored alone;
//!   "created" is never reverted here (that is Delete).
//! - [`Editor::model_at`] gives the model as it was after a version ("show the view as it was").

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::*;

/// What a change changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Field {
    Created,
    Deleted,
    /// Something put into a folder or onto a view (`after` names it).
    Added,
    /// Something taken out of a folder (`before` names it).
    Removed,
    Name,
    Documentation,
    Purpose,
    Viewpoint,
    /// A note's text.
    Text,
    /// A user property (`key`); `None` before = added, `None` after = removed.
    Property,
    /// A figure's position and size.
    Bounds,
    /// The number of a connection's bendpoints.
    Bendpoints,
    /// A stored attribute (`key`, e.g. `fillColor`).
    Attribute,
    /// A feature (`key`, e.g. `labelExpression`).
    Feature,
    /// A relationship's or connection's source.
    Source,
    Target,
    /// The folder a concept, view or folder is in.
    Folder,
    /// The figure or view a figure is in.
    Parent,
    /// A specialization of the model (`key`: its name).
    Specialization,
    /// An image of the archive (`key`: its path).
    Image,
    /// The model's version attribute.
    Version,
    /// Kept parts Beam does not edit itself (an import or a script changed them).
    Other,
}

/// One field change. See the module documentation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FieldChange {
    /// The object changed: the one asked for, or for a view one of its figures or connections.
    pub object: String,
    /// Its name now, or the last one the log knows (for a figure: its concept's).
    pub object_name: Option<String>,
    /// Its type: a concept's (`BusinessActor`, `AccessRelationship`; for a figure its concept's),
    /// a figure's own (`Note`, `Group`, …); `None` for models, folders and views.
    pub object_kind: Option<String>,
    pub field: Field,
    /// Property, attribute or feature name.
    pub key: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Sets `before` again: a [`Command::Restore`] of this version; `None` when the object is gone,
    /// already holds it, the field has no command of its own, or the change touched several objects.
    pub restore: Option<Command>,
    /// How many later transactions changed the same field of the same object (`0`: this is its
    /// newest change). A restore overwrites them, so the user is asked first.
    pub later: u32,
    /// The newest transaction that restored this change (set `before` again from the history).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub restored_in: Option<u64>,
    /// The value differs now, but the change touched several objects: it is not set back alone,
    /// only with the whole change (24d).
    pub whole_change_only: bool,
}

/// One transaction that changed the object.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct HistoryEntry {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub time: i64,
    pub author: String,
    pub label: String,
    pub kind: TxKind,
    /// A restore from the history: the version whose change it set back.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub restores: Option<u64>,
    /// The user's own import, merge, script run or change over the REST API that is not undone: in a
    /// shared model it can be undone as a whole ([`crate::sync::SyncClient::undo_version`]).
    pub undoable: bool,
    pub changes: Vec<FieldChange>,
}

/// The objects whose changes an object's history shows.
struct Scope {
    target: String,
    members: HashSet<String>,
}

fn bounds_text(b: &Option<Bounds>) -> Option<String> {
    b.as_ref().map(|b| format!("{}, {} ({} × {})", b.x, b.y, b.width, b.height))
}

fn property_changes(before: &[Property], after: &[Property]) -> Vec<(String, Option<String>, Option<String>)> {
    let key = |p: &Property| p.key.clone().unwrap_or_default();
    let value = |p: &Property| p.value.clone().unwrap_or_default();
    let mut out = Vec::new();
    // Entries pair up by key in order (the n-th "Owner" before with the n-th after).
    let mut used = vec![false; after.len()];
    for b in before {
        match after.iter().enumerate().find(|(i, a)| !used[*i] && key(a) == key(b)) {
            Some((i, a)) => {
                used[i] = true;
                if value(a) != value(b) {
                    out.push((key(b), Some(value(b)), Some(value(a))));
                }
            }
            None => out.push((key(b), Some(value(b)), None)),
        }
    }
    for (a, _) in after.iter().zip(&used).filter(|(_, u)| !**u) {
        out.push((key(a), None, Some(value(a))));
    }
    out
}

fn attr_changes(before: &[(String, String)], after: &[(String, String)]) -> Vec<(String, Option<String>, Option<String>)> {
    let get = |list: &[(String, String)], k: &str| list.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    let mut keys: Vec<&String> = before.iter().chain(after).map(|(k, _)| k).collect();
    let mut seen = HashSet::new();
    keys.retain(|k| seen.insert(*k));
    keys.into_iter().filter_map(|k| Some((k.clone(), get(before, k), get(after, k))).filter(|(_, b, a)| b != a)).collect()
}

fn features(children: &[crate::xml::Node]) -> Vec<(String, String)> {
    children
        .iter()
        .filter(|n| n.name == "feature")
        .filter_map(|n| Some((n.attr("name")?.to_string(), n.attr("value").unwrap_or_default().to_string())))
        .collect()
}

/// Ids an inserted figure brings along (its own, nested figures, connections), with their parent.
fn object_edges(parent: &str, o: &DiagramObject, out: &mut Vec<(String, String)>) {
    out.push((parent.to_string(), o.common.id.clone()));
    for c in &o.source_connections {
        out.push((o.common.id.clone(), c.common.id.clone()));
    }
    for child in &o.children {
        object_edges(&o.common.id, child, out);
    }
}

/// Items and folders a transaction removed and inserted again, with the folder before and after.
fn moved_in_tree(tx: &LoggedTransaction) -> HashMap<String, (String, String)> {
    let mut from = HashMap::new();
    for inv in tx.inverse.iter() {
        match inv {
            Op::InsertItem { folder, item, .. } => {
                if let Some(id) = item.id() {
                    from.insert(id.to_string(), folder.clone());
                }
            }
            Op::InsertFolder { parent, folder, .. } => {
                from.insert(folder.common.id.clone(), parent.clone());
            }
            _ => {}
        }
    }
    let mut out = HashMap::new();
    for op in tx.ops.iter() {
        let (id, to) = match op {
            Op::InsertItem { folder, item, .. } => (item.id().unwrap_or_default().to_string(), folder),
            Op::InsertFolder { parent, folder, .. } => (folder.common.id.clone(), parent),
            _ => continue,
        };
        if let Some(f) = from.get(&id) {
            out.insert(id, (f.clone(), to.clone()));
        }
    }
    out
}

/// How many objects a transaction changed: each op's subject, not the folder or figure it was put
/// into. One field of a change to several objects is not restored alone (24c).
fn changed_objects(tx: &LoggedTransaction, model_id: &str) -> usize {
    let mut ids: HashSet<&str> = HashSet::new();
    for op in tx.ops.iter() {
        let id = match op {
            Op::InsertItem { item, .. } => match item.id() {
                Some(id) => id,
                None => continue,
            },
            Op::InsertObject { object, .. } => &object.common.id,
            Op::InsertConnection { connection, .. } => &connection.common.id,
            Op::InsertFolder { folder, .. } => &folder.common.id,
            Op::RemoveItem { id }
            | Op::RemoveObject { id }
            | Op::RemoveConnection { id }
            | Op::RemoveFolder { id }
            | Op::MoveObject { id, .. }
            | Op::MoveItem { id, .. }
            | Op::MoveFolder { id, .. }
            | Op::MoveConnectionEnd { id, .. }
            | Op::SetEnds { id, .. }
            | Op::SetConcept { id, .. }
            | Op::SetBounds { id, .. }
            | Op::SetName { id, .. }
            | Op::SetDocumentation { id, .. }
            | Op::SetProperties { id, .. }
            | Op::SetViewpoint { id, .. }
            | Op::SetContent { id, .. }
            | Op::SetBendpoints { id, .. }
            | Op::SetAttr { id, .. }
            | Op::SetFeature { id, .. }
            | Op::SetAttrs { id, .. }
            | Op::SetExtraChildren { id, .. } => id,
            // The other end's list of incoming connections: bookkeeping for the connection.
            Op::SetTargetConnections { .. } => continue,
            Op::SetPurpose { .. } | Op::InsertProfile { .. } | Op::RemoveProfile { .. } | Op::SetImage { .. } | Op::SetModelVersion { .. } => model_id,
        };
        ids.insert(id);
    }
    ids.len()
}

/// One field of one object: what "a later change to the same field" compares.
type FieldKey = (String, Field, Option<String>);

fn item_name(item: &Item) -> Option<String> {
    match item {
        Item::Element(e) => e.common.name.clone(),
        Item::Relationship(r) => r.common.name.clone(),
        Item::Diagram(d) => d.common.name.clone(),
        Item::Other(n) => n.attr("name").map(str::to_string),
    }
}

impl Editor {
    /// Is transaction `seq` one of this user's changes of many things at once, and not undone?
    pub(crate) fn can_undo_whole(&self, seq: u64) -> bool {
        let own = self.logged(seq).is_some_and(|t| t.kind == TxKind::Replace && t.author == self.author);
        own && !self.is_undone(seq)
    }

    /// Undone, and not redone since.
    fn is_undone(&self, seq: u64) -> bool {
        let (mut newest, mut undone) = (seq, false);
        for t in self.log.iter().filter(|t| t.seq > seq) {
            if t.of == Some(newest) {
                (newest, undone) = (t.seq, !undone);
            }
        }
        undone
    }

    /// Every logged transaction that changed `id`, newest first. See the module documentation.
    pub fn object_history(&self, id: &str) -> Vec<HistoryEntry> {
        let scope = self.scope(id);
        let known = self.known();
        let name = |id: &str| self.name_now(id).or_else(|| known.get(id).and_then(|k| k.0.clone()));
        let kind = |id: &str| self.kind_now(id).or_else(|| known.get(id).and_then(|k| k.1.clone()));
        // Filled from the newest transaction back: how often each field changed after the one at
        // hand, and which restore set back which change (reverted version and field: the restore).
        let mut later: HashMap<FieldKey, u32> = HashMap::new();
        let mut restored: HashMap<(u64, FieldKey), u64> = HashMap::new();
        let mut out = Vec::new();
        for tx in self.log.iter().rev() {
            let mut changes: Vec<FieldChange> = Vec::new();
            let moved = moved_in_tree(tx);
            for (op, inv) in tx.ops.iter().zip(tx.inverse.iter()) {
                for (object, field, key, before, after) in self.op_changes(&scope, op, inv, &moved, &name) {
                    // Several ops on one field in a transaction: the first before, the last after.
                    if let Some(c) = changes.iter_mut().find(|c| c.object == object && c.field == field && c.key == key) {
                        c.after = after;
                    } else {
                        let (object_name, object_kind) = (name(&object), kind(&object));
                        changes.push(FieldChange {
                            object,
                            object_name,
                            object_kind,
                            field,
                            key,
                            before,
                            after,
                            restore: None,
                            later: 0,
                            restored_in: None,
                            whole_change_only: false,
                        });
                    }
                }
            }
            changes.retain(|c| c.before != c.after || matches!(c.field, Field::Created | Field::Deleted | Field::Other));
            if changes.is_empty() {
                continue;
            }
            let several = changed_objects(tx, &self.model.common.id) > 1;
            for c in &mut changes {
                let field: FieldKey = (c.object.clone(), c.field, c.key.clone());
                c.later = later.get(&field).copied().unwrap_or(0);
                c.restored_in = restored.get(&(tx.seq, field)).copied();
                c.restore = self.restore_command(c).map(|command| Command::Restore { reverts: tx.seq, command: Box::new(command) });
                if several && c.restore.is_some() {
                    c.restore = None;
                    c.whole_change_only = true;
                }
            }
            for c in &changes {
                let field: FieldKey = (c.object.clone(), c.field, c.key.clone());
                if let Some(reverted) = tx.restores {
                    restored.entry((reverted, field.clone())).or_insert(tx.seq);
                }
                *later.entry(field).or_default() += 1;
            }
            out.push(HistoryEntry {
                seq: tx.seq,
                time: tx.time,
                author: tx.author.clone(),
                label: tx.label.clone(),
                kind: tx.kind,
                restores: tx.restores,
                undoable: self.can_undo_whole(tx.seq),
                changes,
            });
        }
        out
    }

    /// The model as it was after version `seq`, from the log; `None` when the log does not reach
    /// back that far (it starts where the editor took the model over) or `seq` is in the future.
    pub fn model_at(&self, seq: u64) -> Option<Model> {
        if seq < self.first_version() || seq > self.version() {
            return None;
        }
        let mut model = self.model.clone();
        let mut index = ModelIndex::build(&model);
        for tx in self.log.iter().rev().take_while(|t| t.seq > seq) {
            run(&mut model, &mut index, tx.inverse.iter().rev().cloned().collect()).ok()?;
        }
        Some(model)
    }

    /// The object and, for a view, every figure and connection that is or was on it.
    fn scope(&self, id: &str) -> Scope {
        let mut members = HashSet::from([id.to_string()]);
        if self.indexed().kind(id) == Some(Kind::Diagram) {
            if let Some(d) = self.indexed().diagram(id) {
                let mut edges = Vec::new();
                for o in &d.children {
                    object_edges(id, o, &mut edges);
                }
                members.extend(edges.into_iter().map(|(_, child)| child));
            }
            // Figures the log put on the view or moved, gone or not: parent to child, until nothing new.
            let mut edges = Vec::new();
            for op in self.log.iter().flat_map(|t| t.ops.iter().chain(t.inverse.iter())) {
                match op {
                    Op::InsertObject { parent, object, .. } => object_edges(parent, object, &mut edges),
                    Op::InsertConnection { owner, connection, .. } => edges.push((owner.clone(), connection.common.id.clone())),
                    Op::MoveObject { id, parent, .. } => edges.push((parent.clone(), id.clone())),
                    _ => {}
                }
            }
            loop {
                let before = members.len();
                for (parent, child) in &edges {
                    if members.contains(parent) {
                        members.insert(child.clone());
                    }
                }
                if members.len() == before {
                    break;
                }
            }
        }
        Scope { target: id.to_string(), members }
    }

    /// The object's name in the model now; a figure's is its concept's (or its own, for a note or group).
    fn name_now(&self, id: &str) -> Option<String> {
        let at = self.indexed();
        if let Some((_, o)) = at.object(id) {
            if let Some(concept) = &o.archimate_element {
                return at.common(concept).and_then(|c| c.name.clone());
            }
        }
        if let Some((_, _, c)) = at.connection(id) {
            if let Some(r) = &c.archimate_relationship {
                return at.common(r).and_then(|c| c.name.clone());
            }
        }
        at.common(id).and_then(|c| c.name.clone())
    }

    /// The object's type in the model now (see [`FieldChange::object_kind`]).
    fn kind_now(&self, id: &str) -> Option<String> {
        let at = self.indexed();
        let own = match (at.object(id), at.connection(id)) {
            (Some((_, o)), _) => o.archimate_element.as_deref().and_then(|c| at.concept_type(c)).unwrap_or(&o.kind),
            (_, Some((_, _, c))) => c.archimate_relationship.as_deref().and_then(|r| at.concept_type(r)).unwrap_or(&c.kind),
            _ => at.concept_type(id)?,
        };
        Some(own.to_string())
    }

    /// The last name and the type the log knows for each object it inserted or removed.
    fn known(&self) -> HashMap<String, (Option<String>, Option<String>)> {
        let mut known: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
        // Figures and connections with the concept they show (or their own type).
        let mut shows: Vec<(String, Option<String>, String)> = Vec::new();
        let figure = |o: &DiagramObject, shows: &mut Vec<_>, known: &mut HashMap<_, _>| {
            let mut stack = vec![o];
            while let Some(o) = stack.pop() {
                known.insert(o.common.id.clone(), (o.common.name.clone(), Some(o.kind.clone())));
                shows.push((o.common.id.clone(), o.archimate_element.clone(), o.kind.clone()));
                for c in &o.source_connections {
                    known.insert(c.common.id.clone(), (c.common.name.clone(), Some(c.kind.clone())));
                    shows.push((c.common.id.clone(), c.archimate_relationship.clone(), c.kind.clone()));
                }
                stack.extend(&o.children);
            }
        };
        for op in self.log.iter().flat_map(|t| t.ops.iter().chain(t.inverse.iter())) {
            match op {
                Op::InsertItem { item, .. } => {
                    let kind = match item {
                        Item::Element(e) => Some(e.kind.clone()),
                        Item::Relationship(r) => Some(r.kind.clone()),
                        _ => None,
                    };
                    if let Some(id) = item.id() {
                        known.insert(id.to_string(), (item_name(item), kind));
                    }
                }
                Op::InsertFolder { folder, .. } => {
                    known.insert(folder.common.id.clone(), (folder.common.name.clone(), None));
                }
                Op::InsertObject { object, .. } => figure(object, &mut shows, &mut known),
                Op::InsertConnection { connection, .. } => {
                    known.insert(connection.common.id.clone(), (connection.common.name.clone(), Some(connection.kind.clone())));
                    shows.push((connection.common.id.clone(), connection.archimate_relationship.clone(), connection.kind.clone()));
                }
                Op::SetName { id, name } => known.entry(id.clone()).or_default().0 = name.clone(),
                _ => {}
            }
        }
        for (id, concept, own) in shows {
            let Some(concept) = concept else { continue };
            let then = known.get(&concept).cloned().unwrap_or_default();
            let name = self.name_now(&concept).or(then.0);
            let kind = self.kind_now(&concept).or(then.1).unwrap_or(own);
            known.insert(id, (name, Some(kind)));
        }
        known
    }

    /// The field changes one op (with its inverse) makes inside the scope.
    #[allow(clippy::type_complexity)]
    fn op_changes(
        &self,
        scope: &Scope,
        op: &Op,
        inv: &Op,
        moved: &HashMap<String, (String, String)>,
        name: &dyn Fn(&str) -> Option<String>,
    ) -> Vec<(String, Field, Option<String>, Option<String>, Option<String>)> {
        let mine = |id: &str| scope.members.contains(id);
        let one = |id: &str, field: Field, before: Option<String>, after: Option<String>| vec![(id.to_string(), field, None, before, after)];
        let keyed = |id: &str, field: Field, list: Vec<(String, Option<String>, Option<String>)>| {
            list.into_iter().map(|(k, b, a)| (id.to_string(), field, Some(k), b, a)).collect()
        };
        let model_id = &self.model.common.id;
        // Moved in the model tree (removed and inserted again): one folder change.
        let tree_move = |id: &str, inserted: bool| {
            let (from, to) = moved.get(id)?;
            Some(if inserted && from != to { one(id, Field::Folder, name(from), name(to)) } else { vec![] })
        };
        match (op, inv) {
            (Op::InsertItem { item, .. }, _) if mine(item.id().unwrap_or_default()) && moved.contains_key(item.id().unwrap_or_default()) => {
                tree_move(item.id().unwrap_or_default(), true).unwrap_or_default()
            }
            (Op::InsertFolder { folder, .. }, _) if mine(&folder.common.id) && moved.contains_key(&folder.common.id) => {
                tree_move(&folder.common.id, true).unwrap_or_default()
            }
            (Op::RemoveItem { id } | Op::RemoveFolder { id }, _) if mine(id) && moved.contains_key(id) => vec![],
            (Op::InsertItem { folder, item, .. }, _) => {
                let id = item.id().unwrap_or_default();
                if mine(id) {
                    one(id, Field::Created, None, item_name(item))
                } else if *folder == scope.target {
                    one(folder, Field::Added, None, item_name(item))
                } else {
                    vec![]
                }
            }
            (Op::InsertFolder { parent, folder, .. }, _) => {
                if mine(&folder.common.id) {
                    one(&folder.common.id, Field::Created, None, folder.common.name.clone())
                } else if *parent == scope.target {
                    one(parent, Field::Added, None, folder.common.name.clone())
                } else {
                    vec![]
                }
            }
            (Op::RemoveItem { id } | Op::RemoveFolder { id }, inv) => {
                let container = match inv {
                    Op::InsertItem { folder, .. } => Some(folder),
                    Op::InsertFolder { parent, .. } => Some(parent),
                    _ => None,
                };
                if mine(id) {
                    one(id, Field::Deleted, name(id), None)
                } else if container == Some(&scope.target) {
                    one(&scope.target, Field::Removed, name(id), None)
                } else {
                    vec![]
                }
            }
            (Op::InsertObject { object, .. }, _) if mine(&object.common.id) => one(&object.common.id, Field::Created, None, name(&object.common.id)),
            (Op::InsertConnection { connection, .. }, _) if mine(&connection.common.id) => {
                one(&connection.common.id, Field::Created, None, name(&connection.common.id))
            }
            (Op::RemoveObject { id } | Op::RemoveConnection { id }, _) if mine(id) => one(id, Field::Deleted, name(id), None),
            (Op::SetName { id, name: after }, Op::SetName { name: before, .. }) if mine(id) => one(id, Field::Name, before.clone(), after.clone()),
            (Op::SetDocumentation { id, documentation: after }, Op::SetDocumentation { documentation: before, .. }) if mine(id) => {
                one(id, Field::Documentation, before.clone(), after.clone())
            }
            (Op::SetPurpose { purpose: after }, Op::SetPurpose { purpose: before }) if mine(model_id) => {
                one(model_id, Field::Purpose, before.clone(), after.clone())
            }
            (Op::SetViewpoint { id, viewpoint: after }, Op::SetViewpoint { viewpoint: before, .. }) if mine(id) => {
                one(id, Field::Viewpoint, before.clone(), after.clone())
            }
            (Op::SetContent { id, content: after }, Op::SetContent { content: before, .. }) if mine(id) => one(id, Field::Text, before.clone(), after.clone()),
            (Op::SetProperties { id, properties: after }, Op::SetProperties { properties: before, .. }) if mine(id) => {
                keyed(id, Field::Property, property_changes(before, after))
            }
            (Op::SetBounds { id, bounds: after }, Op::SetBounds { bounds: before, .. }) if mine(id) => {
                one(id, Field::Bounds, bounds_text(before), bounds_text(after))
            }
            (Op::SetBendpoints { id, bendpoints: after }, Op::SetBendpoints { bendpoints: before, .. }) if mine(id) => {
                one(id, Field::Bendpoints, Some(before.len().to_string()), Some(after.len().to_string()))
            }
            (Op::SetAttr { id, key, value: after }, Op::SetAttr { value: before, .. }) if mine(id) => {
                vec![(id.clone(), Field::Attribute, Some(key.clone()), before.clone(), after.clone())]
            }
            (Op::SetAttrs { id, attrs: after }, Op::SetAttrs { attrs: before, .. }) if mine(id) => keyed(id, Field::Attribute, attr_changes(before, after)),
            (Op::SetFeature { id, name: key, value: after }, Op::SetFeature { value: before, .. }) if mine(id) => {
                vec![(id.clone(), Field::Feature, Some(key.clone()), before.clone(), after.clone())]
            }
            (Op::SetExtraChildren { id, children: after }, Op::SetExtraChildren { children: before, .. }) if mine(id) => {
                let mut out: Vec<_> = keyed(id, Field::Feature, attr_changes(&features(before), &features(after)));
                let others = |list: &[crate::xml::Node]| list.iter().filter(|n| n.name != "feature").cloned().collect::<Vec<_>>();
                if others(before) != others(after) {
                    out.push((id.clone(), Field::Other, None, None, None));
                }
                out
            }
            (Op::SetEnds { id, source, target }, Op::SetEnds { source: s0, target: t0, .. }) if mine(id) => {
                let mut out = Vec::new();
                if s0 != source {
                    out.extend(one(id, Field::Source, name(s0), name(source)));
                }
                if t0 != target {
                    out.extend(one(id, Field::Target, name(t0), name(target)));
                }
                out
            }
            // The concept shown got another type (story 97): it is a new concept.
            (Op::SetConcept { id, concept }, Op::SetConcept { concept: old, .. }) if mine(id) => one(id, Field::Other, name(old), name(concept)),
            (Op::MoveConnectionEnd { id, source_end, object, .. }, Op::MoveConnectionEnd { object: old, .. }) if mine(id) && old != object => {
                one(id, if *source_end { Field::Source } else { Field::Target }, name(old), name(object))
            }
            (Op::MoveObject { id, parent, .. }, Op::MoveObject { parent: old, .. }) if mine(id) && old != parent => {
                one(id, Field::Parent, name(old), name(parent))
            }
            (
                Op::MoveItem { id, folder: to, .. } | Op::MoveFolder { id, parent: to, .. },
                Op::MoveItem { folder: from, .. } | Op::MoveFolder { parent: from, .. },
            ) if from != to => {
                if mine(id) {
                    one(id, Field::Folder, name(from), name(to))
                } else if *to == scope.target {
                    one(to, Field::Added, None, name(id))
                } else if *from == scope.target {
                    one(from, Field::Removed, name(id), None)
                } else {
                    vec![]
                }
            }
            (Op::InsertProfile { profile, .. }, _) if mine(model_id) => {
                vec![(model_id.clone(), Field::Specialization, profile.attr("name").map(str::to_string), None, profile.attr("name").map(str::to_string))]
            }
            (Op::RemoveProfile { .. }, Op::InsertProfile { profile, .. }) if mine(model_id) => {
                vec![(model_id.clone(), Field::Specialization, profile.attr("name").map(str::to_string), profile.attr("name").map(str::to_string), None)]
            }
            (Op::SetImage { path, bytes }, Op::SetImage { bytes: old, .. }) if mine(model_id) => {
                let size = |b: &Option<Vec<u8>>| b.as_ref().map(|b| format!("{} bytes", b.len()));
                vec![(model_id.clone(), Field::Image, Some(path.clone()), size(old), size(bytes))]
            }
            (Op::SetModelVersion { version: after }, Op::SetModelVersion { version: before }) if mine(model_id) => {
                one(model_id, Field::Version, before.clone(), after.clone())
            }
            _ => vec![],
        }
    }

    /// The command that sets a change's value before again, if it makes a difference now.
    fn restore_command(&self, c: &FieldChange) -> Option<Command> {
        let at = self.indexed();
        at.kind(&c.object)?;
        let common = at.common(&c.object);
        let text = |v: &Option<String>| v.clone().unwrap_or_default();
        let id = c.object.clone();
        let differs = |now: Option<String>| now.unwrap_or_default() != text(&c.before);
        match c.field {
            Field::Name if differs(common?.name.clone()) => Some(Command::Rename { id, name: text(&c.before) }),
            Field::Documentation if differs(common?.documentation.clone()) => Some(Command::SetDocumentation { id, text: text(&c.before) }),
            Field::Purpose if differs(self.model.purpose.clone()) => Some(Command::SetPurpose { text: text(&c.before) }),
            Field::Viewpoint if differs(at.diagram(&id)?.viewpoint.clone()) => Some(Command::SetViewpoint { view: id, viewpoint: text(&c.before) }),
            Field::Text => {
                let now = common?.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.clone());
                differs(now).then(|| Command::SetNoteText { id, text: text(&c.before) })
            }
            Field::Bounds => {
                let (_, o) = at.object(&id)?;
                if bounds_text(&o.bounds) == c.before {
                    return None;
                }
                let b = c.before.as_deref()?;
                let n: Vec<i32> = b.split(|ch: char| !(ch.is_ascii_digit() || ch == '-')).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
                let [x, y, width, height] = n[..] else { return None };
                Some(Command::SetBounds { changes: vec![BoundsChange { id, x, y, width, height }] })
            }
            Field::Attribute => {
                let key = c.key.clone()?;
                let now = common?.extra_attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
                (now != c.before).then(|| Command::SetAttribute { id, key, value: c.before.clone() })
            }
            Field::Feature => {
                let key = c.key.clone()?;
                let now = features(&common?.extra_children).into_iter().find(|(k, _)| *k == key).map(|(_, v)| v);
                (now != c.before).then(|| Command::SetFeature { ids: vec![id], name: key, value: c.before.clone() })
            }
            Field::Property => {
                let key = c.key.clone()?;
                let mut list = common?.properties.clone();
                let at_key = list.iter().position(|p| p.key.as_deref().unwrap_or_default() == key);
                match (at_key, &c.before) {
                    (Some(i), Some(v)) if list[i].value.as_deref().unwrap_or_default() != v => list[i].value = Some(v.clone()),
                    (Some(i), None) => {
                        list.remove(i);
                    }
                    (None, Some(v)) => list.push(Property { key: Some(key), value: Some(v.clone()) }),
                    _ => return None,
                }
                Some(Command::SetProperties { id, properties: list })
            }
            _ => None,
        }
    }
}
