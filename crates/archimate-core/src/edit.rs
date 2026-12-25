//! Editing with undo/redo.
//!
//! Design (knowledge/archi-internals/commands-and-editing.md §7): every user command compiles to
//! a list of primitive [`Op`]s. Applying an op returns its inverse; a command is one transaction,
//! rolled back as a whole if any op fails. Removals address objects by id, so list indices are
//! captured when the op runs, not when the command is built (a known weakness of Archi's
//! GEF commands).
//!
//! Delete cascades follow Archi:
//! - [`Editor::delete_from_model`] = `DeleteCommandHandler`: the concepts, all their relationships
//!   recursively (incl. relationships on relationships), and every diagram object/connection that
//!   references them in any view.
//! - [`Editor::delete_from_view`] = `DiagramCommandFactory.createDeleteDiagramObjectCommand`: the
//!   diagram objects with their children and all attached connections; the model is untouched.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::arm;
use crate::catalog::{self, FOLDER_RELATIONS};
use crate::ids::{self, Keep, RepairedId};
use crate::index::{Indexed, Kind, ModelIndex, Spot};
use crate::model::*;
use crate::rules::{Rules, Violation};

mod change_type;
mod clipboard;
mod collab;
mod command;
mod diff;
mod drop;
mod history;
mod incoming;
pub(crate) use incoming::is_image_path;
mod log;
mod patch;
mod reconnect;
pub use clipboard::Clip;
pub use command::{BoundsChange, Command, NestMove, NestRelation, Outcome};
pub(crate) use diff::walk_folders;
pub use diff::{diff, patch};
pub use history::{Field, FieldChange, HistoryEntry};
pub use log::{replay_ops, ChangeInfo, LogFile, LoggedTransaction, TxKind, LOG_FORMAT, LOG_KIND};
pub use patch::Patch;
mod attributes;
mod layout;
mod legend;
mod structure;
pub use layout::{default_figure_size, Align, Match, Order};
mod format;
mod magic;
mod property_merge;
pub use format::FormatSource;
mod router;
mod specializations;
mod tree;
pub use specializations::{concept_types, specialization, NewImage, Specialization, SpecializationInfo};
pub use tree::{FindMatch, FindQuery};

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum EditError {
    #[error("not found: {id}")]
    NotFound { id: String },
    #[error("unknown element type: {kind}")]
    UnknownType { kind: String },
    #[error("model has no top-level folder of type '{folder}'")]
    MissingFolder { folder: String },
    #[error("relationship not allowed: {violation:?}")]
    NotAllowed { violation: Violation },
    #[error("nothing to do")]
    Empty,
    /// Not a view, Group or ArchiMate element figure; or would put an object inside itself or on another view.
    #[error("cannot nest into {id}")]
    InvalidParent { id: String },
    /// Nesting does not offer this relationship type here (see [`crate::arm::offered_kinds`]).
    #[error("nesting does not offer {kind}")]
    NotOffered { kind: String },
    /// Top-level folders can't be renamed (Archi `RenameCommandHandler.canRename`).
    #[error("cannot rename {id}")]
    NotRenamable { id: String },
    /// A connection's objects don't show the relationship's source and target.
    #[error("connection ends do not match the relationship")]
    EndsMismatch,
    /// The command names a value that is no longer there (someone changed it meanwhile;
    /// collaboration concept §3.5).
    #[error("changed meanwhile: {id}")]
    Changed { id: String },
    /// A specialization's name is blank or used twice for one concept type, or the type of one in
    /// use would change (Archi's Specializations Manager refuses these edits).
    #[error("invalid specialization: {name}")]
    InvalidSpecialization { name: String },
    /// The sender may not change this model (a viewer, concept §6); the collaboration server
    /// refuses the command before running it.
    #[error("not allowed to change this model")]
    Forbidden,
    /// An insert would add an id the model already has (collaboration concept §3.4): refused
    /// instead of corrupting the model.
    #[error("duplicate id: {id}")]
    DuplicateId { id: String },
    /// Undo or redo of a change that is not the sender's own, not of a kind that can be undone or
    /// redone, or no longer in the log (collaboration concept §3.6).
    #[error("cannot undo or redo change {seq}")]
    NotUndoable {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
    },
    /// A restore from the history that cannot run: its version is not in the past, or it holds
    /// another restore (24c).
    #[error("cannot restore: {reason}")]
    InvalidRestore { reason: String },
    /// A patch (an import, a script run) or another command that no Beam makes: refused before it
    /// changes anything (`edit/patch.rs`, `edit/incoming.rs`, stories 144 and 154).
    #[error("invalid change: {reason}")]
    InvalidPatch { reason: String },
    /// The change's message would be larger than the shared model's server takes (bytes).
    #[error("too large for the server: {size} bytes, at most {limit}")]
    TooLarge { size: usize, limit: usize },
    /// The shared model itself is as large as its server lets one become (bytes): only what makes it
    /// smaller still goes.
    #[error("the model is too large for the server: {size} bytes, at most {limit}")]
    ModelTooLarge { size: usize, limit: usize },
}

/// Primitive, invertible model change. Serialisable, so a transaction's ops can be logged and sent
/// (JSON: `{ "op": "setName", "id": "…", "name": "…" }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Op {
    /// Insert into a folder (`index: None` = append).
    InsertItem {
        folder: String,
        index: Option<usize>,
        item: Item,
    },
    RemoveItem {
        id: String,
    },
    /// Insert into a diagram or into a diagram object (nesting).
    InsertObject {
        parent: String,
        index: Option<usize>,
        object: Box<DiagramObject>,
    },
    RemoveObject {
        id: String,
    },
    /// Move a diagram object (with its subtree and connections) into another parent (reparent).
    MoveObject {
        id: String,
        parent: String,
        index: Option<usize>,
    },
    /// Insert into the `sourceConnections` of a diagram object; the id also goes into the
    /// target's `targetConnections` (`target_index: None` = append, like Archi's `connect`).
    InsertConnection {
        owner: String,
        index: Option<usize>,
        target_index: Option<usize>,
        connection: Box<Connection>,
    },
    RemoveConnection {
        id: String,
    },
    SetBounds {
        id: String,
        bounds: Option<Bounds>,
    },
    SetName {
        id: String,
        name: Option<String>,
    },
    SetDocumentation {
        id: String,
        documentation: Option<String>,
    },
    /// Replace the whole user property list (Archi's property commands each change one entry;
    /// the resulting list is the same).
    SetProperties {
        id: String,
        properties: Vec<Property>,
    },
    /// The model's `purpose` (Archi: Model "Purpose" field).
    SetPurpose {
        purpose: Option<String>,
    },
    /// A view's viewpoint id (`None` = no viewpoint).
    SetViewpoint {
        id: String,
        viewpoint: Option<String>,
    },
    /// A note's text (`content` child element).
    SetContent {
        id: String,
        content: Option<String>,
    },
    SetBendpoints {
        id: String,
        bendpoints: Vec<Bendpoint>,
    },
    /// Set (or with `None` remove) a stored attribute kept in `extra_attrs`, e.g. `fillColor`.
    SetAttr {
        id: String,
        key: String,
        value: Option<String>,
    },
    /// A feature (`<feature name=… value=…/>`, e.g. `labelExpression`); `None` removes it.
    SetFeature {
        id: String,
        name: String,
        value: Option<String>,
    },
    /// Insert a sub-folder into a folder (`index: None` = append).
    InsertFolder {
        parent: String,
        index: Option<usize>,
        folder: Box<Folder>,
    },
    /// Add a profile (specialization) to the model's list (`index: None` = after the last one).
    InsertProfile {
        index: Option<usize>,
        profile: Box<crate::xml::Node>,
    },
    RemoveProfile {
        id: String,
    },
    /// Change a relationship's source and target concepts.
    SetEnds {
        id: String,
        source: String,
        target: String,
    },
    /// Make a figure show another element, or a connection another relationship (a concept that got
    /// another type is a new concept, story 97).
    SetConcept {
        id: String,
        concept: String,
    },
    /// Move one end of a connection to another diagram object (`index`: position in the new
    /// object's source/target list, `None` = append, as Archi's `connect`).
    MoveConnectionEnd {
        id: String,
        source_end: bool,
        object: String,
        index: Option<usize>,
    },
    RemoveFolder {
        id: String,
    },
    /// Move a concept, view or kept item into `folder` at `index` (`None` = append).
    MoveItem {
        id: String,
        folder: String,
        index: Option<usize>,
    },
    /// Move a folder into `parent` (a folder, or the model for a top-level folder) at `index`.
    MoveFolder {
        id: String,
        parent: String,
        index: Option<usize>,
    },
    /// Replace a diagram object's or connection's `targetConnections` list (its order is Archi's).
    SetTargetConnections {
        id: String,
        ids: Vec<String>,
    },
    /// Replace all attributes kept in `extra_attrs`, in order.
    SetAttrs {
        id: String,
        attrs: Vec<(String, String)>,
    },
    /// Replace all kept child elements (`extra_children`: features, note text, profiles, …), in order.
    SetExtraChildren {
        id: String,
        children: Vec<crate::xml::Node>,
    },
    /// Add, replace or (with `None`) remove an image of the archive (`images/…`).
    SetImage {
        path: String,
        bytes: Option<Vec<u8>>,
    },
    /// The model's `version` attribute.
    SetModelVersion {
        version: Option<String>,
    },
}

// ───────────────────────── model navigation (mutable) ─────────────────────────
//
// Every op finds its target through the editor's id index (`crate::index`), never by walking the
// folders and views, and keeps the index up to date.

fn find_object_mut<'a>(list: &'a mut [DiagramObject], id: &str) -> Option<&'a mut DiagramObject> {
    for o in list.iter_mut() {
        if o.common.id == id {
            return Some(o);
        }
        if let Some(found) = find_object_mut(&mut o.children, id) {
            return Some(found);
        }
    }
    None
}

/// The figure whose `sourceConnections` hold connections starting at `id`: the figure itself, or
/// for a connection the figure that owns it.
fn connection_owner(at: Indexed, id: &str) -> Option<String> {
    match at.kind(id)? {
        Kind::Object => Some(id.to_string()),
        Kind::Connection => at.parent(id).map(str::to_string),
        _ => None,
    }
}

fn object_mut<'m>(model: &'m mut Model, ix: &ModelIndex, id: &str) -> Option<&'m mut DiagramObject> {
    match ix.spot_mut(model, id)? {
        Spot::Object(o) => Some(o),
        _ => None,
    }
}

/// Child list of a view or a diagram object.
fn children_mut<'m>(model: &'m mut Model, ix: &ModelIndex, id: &str) -> Option<&'m mut Vec<DiagramObject>> {
    match ix.spot_mut(model, id)? {
        Spot::Item(Item::Diagram(d)) => Some(&mut d.children),
        Spot::Object(o) => Some(&mut o.children),
        _ => None,
    }
}

/// `targetConnections` list of a diagram object or connection.
fn target_list_mut<'m>(model: &'m mut Model, ix: &ModelIndex, id: &str) -> Option<&'m mut Vec<String>> {
    match ix.spot_mut(model, id)? {
        Spot::Object(o) => Some(&mut o.target_connections),
        Spot::Connection(c) => Some(&mut c.target_connections),
        _ => None,
    }
}

/// Shared fields (name, documentation, properties) of any object with an id: the model, a
/// folder, a concept, a view, a diagram object or a connection.
fn common_mut<'m>(model: &'m mut Model, ix: &ModelIndex, id: &str) -> Option<&'m mut Common> {
    match ix.spot_mut(model, id)? {
        Spot::Model(m) => Some(&mut m.common),
        Spot::Folder(f) => Some(&mut f.common),
        Spot::Item(Item::Element(e)) => Some(&mut e.common),
        Spot::Item(Item::Relationship(r)) => Some(&mut r.common),
        Spot::Item(Item::Diagram(d)) => Some(&mut d.common),
        Spot::Item(Item::Other(_)) => None,
        Spot::Object(o) => Some(&mut o.common),
        Spot::Connection(c) => Some(&mut c.common),
    }
}

/// Set (or with `None` remove) a kept attribute; returns the old value.
pub(crate) fn put_attr(c: &mut Common, key: &str, value: Option<String>) -> Option<String> {
    let at = c.extra_attrs.iter().position(|(k, _)| k == key);
    match (at, value) {
        (Some(i), Some(v)) => Some(std::mem::replace(&mut c.extra_attrs[i].1, v)),
        (Some(i), None) => Some(c.extra_attrs.remove(i).1),
        (None, Some(v)) => {
            c.extra_attrs.push((key.to_string(), v));
            None
        }
        (None, None) => None,
    }
}

/// Set (or with `None` remove) a feature (`<feature name=… value=…/>`); returns the old value.
pub(crate) fn put_feature(c: &mut Common, name: &str, value: Option<String>) -> Option<String> {
    let at = c.extra_children.iter().position(|n| n.name == "feature" && n.attr("name") == Some(name));
    let old = at.and_then(|i| c.extra_children[i].attr("value").map(str::to_string));
    match (at, value) {
        (Some(i), Some(v)) => {
            let n = &mut c.extra_children[i];
            if let Some(slot) = n.attrs.iter_mut().find(|(k, _)| k == "value") {
                slot.1 = v;
            } else {
                n.attrs.push(("value".into(), v));
            }
        }
        (Some(i), None) => {
            c.extra_children.remove(i);
        }
        (None, Some(v)) => {
            // Features keep their order (IFeatures.putString appends); the writer places them.
            let mut n = crate::xml::Node::new("feature");
            n.attrs = vec![("name".into(), name.to_string()), ("value".into(), v)];
            let pos = c.extra_children.iter().rposition(|n| n.name == "feature").map_or(0, |i| i + 1);
            c.extra_children.insert(pos, n);
        }
        (None, None) => {}
    }
    old
}

/// Set (or with `None` remove) a note's text (`content` child element); returns the old text.
pub(crate) fn put_content(c: &mut Common, content: Option<String>) -> Option<String> {
    let at = c.extra_children.iter().position(|n| n.name == "content");
    let old = at.map(|i| c.extra_children[i].text.clone());
    match (at, content) {
        (Some(i), Some(text)) => c.extra_children[i].text = text,
        (Some(i), None) => {
            c.extra_children.remove(i);
        }
        (None, Some(text)) => {
            let mut n = crate::xml::Node::new("content");
            n.text = text;
            // EMF order for a note: bounds (written by the writer), features, content.
            let pos = c.extra_children.iter().rposition(|n| n.name == "feature").map_or(0, |i| i + 1);
            c.extra_children.insert(pos, n);
        }
        (None, None) => {}
    }
    old
}

/// EMF does not serialize a String feature equal to its default `""` (metamodel.md §1), so an
/// empty value is stored as "unset".
fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// The diagram or diagram object holding object `id`, its child list and `id`'s position there.
fn object_slot<'m>(model: &'m mut Model, ix: &ModelIndex, id: &str) -> Option<(String, &'m mut Vec<DiagramObject>, usize)> {
    match ix.slot_mut(model, id)? {
        (Kind::Object, Spot::Item(Item::Diagram(d)), at) => Some((d.common.id.clone(), &mut d.children, at)),
        (Kind::Object, Spot::Object(o), at) => Some((o.common.id.clone(), &mut o.children, at)),
        _ => None,
    }
}

/// Bring a figure's flat connection list into the order the file gives it (`io::read_connections`):
/// each connection that starts on a connection right after that one, the others where they are. The
/// positions in ops count in this order, so it must be the same in a model edited live and in one
/// loaded from its file (a restarted server, a client that joined with a snapshot).
fn nest_connections(list: &mut Vec<Connection>) {
    let mut starting_on: HashMap<String, Vec<usize>> = HashMap::new();
    let mut top = Vec::new();
    {
        // Almost always no connection starts on another one: every source is the figure itself.
        let Some(first) = list.first() else { return };
        if list.iter().all(|c| c.source == first.source) {
            return;
        }
        let ids: HashSet<&str> = list.iter().map(|c| c.common.id.as_str()).collect();
        for (i, c) in list.iter().enumerate() {
            if ids.contains(c.source.as_str()) {
                starting_on.entry(c.source.clone()).or_default().push(i);
            } else {
                top.push(i);
            }
        }
    }
    let mut order = Vec::with_capacity(list.len());
    let mut todo: Vec<usize> = top.into_iter().rev().collect();
    while let Some(i) = todo.pop() {
        order.push(i);
        todo.extend(starting_on.remove(&list[i].common.id).into_iter().flatten().rev());
    }
    // Connections that start on each other in a circle hang on none: they stay behind, in order.
    order.extend(starting_on.into_values().flatten().collect::<BTreeSet<_>>());
    if order.is_sorted() {
        return;
    }
    let mut taken: Vec<Option<Connection>> = std::mem::take(list).into_iter().map(Some).collect();
    list.extend(order.into_iter().filter_map(|i| taken[i].take()));
}

fn apply(model: &mut Model, ix: &mut ModelIndex, op: Op) -> Result<Op, EditError> {
    let not_found = |id: &str| EditError::NotFound { id: id.to_string() };
    // An insert never adds an id the model has (two collaborators' ids colliding, or a command
    // run again on a model that already has its result): refused, so the index stays one-to-one.
    let new_id = match &op {
        Op::InsertItem { item, .. } => item.id(),
        Op::InsertObject { object, .. } => Some(object.common.id.as_str()),
        Op::InsertConnection { connection, .. } => Some(connection.common.id.as_str()),
        Op::InsertFolder { folder, .. } => Some(folder.common.id.as_str()),
        _ => None,
    };
    if let Some(id) = new_id.filter(|id| !id.is_empty() && ix.kind(id).is_some()) {
        return Err(EditError::DuplicateId { id: id.to_string() });
    }
    match op {
        Op::InsertItem { folder, index, item } => {
            let id = item.id().unwrap_or_default().to_string();
            let Some(Spot::Folder(f)) = ix.spot_mut(model, &folder) else { return Err(not_found(&folder)) };
            let at = index.unwrap_or(f.items.len()).min(f.items.len());
            f.items.insert(at, item);
            ix.add_item(&f.items[at], &folder, at);
            Ok(Op::RemoveItem { id })
        }
        Op::RemoveItem { id } => {
            let Some((kind, Spot::Folder(f), at)) = ix.slot_mut(model, &id) else { return Err(not_found(&id)) };
            if !matches!(kind, Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other) {
                return Err(not_found(&id));
            }
            let item = f.items.remove(at);
            let folder = f.common.id.clone();
            ix.remove_item(&item);
            Ok(Op::InsertItem { folder, index: Some(at), item })
        }
        Op::InsertObject { parent, index, object } => {
            let id = object.common.id.clone();
            let list = children_mut(model, ix, &parent).ok_or_else(|| not_found(&parent))?;
            let at = index.unwrap_or(list.len()).min(list.len());
            list.insert(at, *object);
            ix.add_object(&list[at], &parent, at);
            Ok(Op::RemoveObject { id })
        }
        Op::RemoveObject { id } => {
            let (parent, list, at) = object_slot(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let object = list.remove(at);
            ix.remove_object(&object);
            Ok(Op::InsertObject { parent, index: Some(at), object: Box::new(object) })
        }
        Op::MoveObject { id, parent, index } => {
            // The new parent must be a view or diagram object outside the moved subtree.
            if !matches!(ix.kind(&parent), Some(Kind::Diagram | Kind::Object)) || ix.is_within(&parent, &id) {
                return Err(not_found(&parent));
            }
            let (old_parent, list, old_index) = object_slot(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let object = list.remove(old_index);
            let Some(list) = children_mut(model, ix, &parent) else {
                children_mut(model, ix, &old_parent).expect("old parent still exists").insert(old_index, object);
                return Err(not_found(&parent));
            };
            let at = index.unwrap_or(list.len()).min(list.len());
            list.insert(at, object);
            ix.moved(&id, &parent, at);
            Ok(Op::MoveObject { id, parent: old_parent, index: Some(old_index) })
        }
        Op::InsertConnection { owner, index, target_index, connection } => {
            let (id, target) = (connection.common.id.clone(), connection.target.clone());
            let o = object_mut(model, ix, &owner).ok_or_else(|| not_found(&owner))?;
            let at = index.unwrap_or(o.source_connections.len()).min(o.source_connections.len());
            o.source_connections.insert(at, *connection);
            nest_connections(&mut o.source_connections);
            let at = o.source_connections.iter().position(|c| c.common.id == id).expect("just inserted");
            ix.add_connection(&o.source_connections[at], &owner, at);
            // A dangling target has no list; the writer only lists connections that exist anyway.
            if let Some(list) = target_list_mut(model, ix, &target) {
                if !list.contains(&id) {
                    list.insert(target_index.unwrap_or(list.len()).min(list.len()), id.clone());
                }
            }
            Ok(Op::RemoveConnection { id })
        }
        Op::RemoveConnection { id } => {
            let Some((Kind::Connection, Spot::Object(o), index)) = ix.slot_mut(model, &id) else { return Err(not_found(&id)) };
            let owner = o.common.id.clone();
            let connection = o.source_connections.remove(index);
            ix.remove_connection(&connection);
            let target_index = target_list_mut(model, ix, &connection.target).and_then(|list| {
                let at = list.iter().position(|c| *c == id)?;
                list.remove(at);
                Some(at)
            });
            Ok(Op::InsertConnection { owner, index: Some(index), target_index, connection: Box::new(connection) })
        }
        Op::SetBounds { id, bounds } => {
            let o = object_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(&mut o.bounds, bounds);
            Ok(Op::SetBounds { id, bounds: old })
        }
        Op::SetName { id, name } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(&mut c.name, name);
            Ok(Op::SetName { id, name: old })
        }
        Op::SetDocumentation { id, documentation } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(&mut c.documentation, documentation);
            Ok(Op::SetDocumentation { id, documentation: old })
        }
        Op::SetProperties { id, properties } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(&mut c.properties, properties);
            Ok(Op::SetProperties { id, properties: old })
        }
        Op::SetViewpoint { id, viewpoint } => {
            let Some(Spot::Item(Item::Diagram(d))) = ix.spot_mut(model, &id) else { return Err(not_found(&id)) };
            let old = std::mem::replace(&mut d.viewpoint, viewpoint);
            Ok(Op::SetViewpoint { id, viewpoint: old })
        }
        Op::SetContent { id, content } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = put_content(c, content);
            Ok(Op::SetContent { id, content: old })
        }
        Op::SetPurpose { purpose } => {
            let old = std::mem::replace(&mut model.purpose, purpose);
            Ok(Op::SetPurpose { purpose: old })
        }
        Op::SetBendpoints { id, bendpoints } => {
            let Some(Spot::Connection(c)) = ix.spot_mut(model, &id) else { return Err(not_found(&id)) };
            let old = std::mem::replace(&mut c.bendpoints, bendpoints);
            Ok(Op::SetBendpoints { id, bendpoints: old })
        }
        Op::InsertProfile { index, profile } => {
            let id = profile.attr("id").unwrap_or("").to_string();
            let children = &mut model.common.extra_children;
            let after_last = children.iter().rposition(|n| n.name == "profile").map_or(children.len(), |i| i + 1);
            children.insert(index.unwrap_or(after_last).min(children.len()), *profile);
            Ok(Op::RemoveProfile { id })
        }
        Op::RemoveProfile { id } => {
            let children = &mut model.common.extra_children;
            let at = children.iter().position(|n| n.name == "profile" && n.attr("id") == Some(id.as_str())).ok_or_else(|| not_found(&id))?;
            let profile = children.remove(at);
            Ok(Op::InsertProfile { index: Some(at), profile: Box::new(profile) })
        }
        Op::SetEnds { id, source, target } => {
            let Some(Spot::Item(Item::Relationship(r))) = ix.spot_mut(model, &id) else { return Err(not_found(&id)) };
            let old_source = std::mem::replace(&mut r.source, source.clone());
            let old_target = std::mem::replace(&mut r.target, target.clone());
            ix.set_ends(&id, &source, &target);
            Ok(Op::SetEnds { id, source: old_source, target: old_target })
        }
        Op::SetConcept { id, concept } => {
            let wanted = ix.kind(&concept);
            let slot = match ix.spot_mut(model, &id) {
                Some(Spot::Object(o)) if wanted == Some(Kind::Element) => &mut o.archimate_element,
                Some(Spot::Connection(c)) if wanted == Some(Kind::Relationship) => &mut c.archimate_relationship,
                Some(Spot::Object(_) | Spot::Connection(_)) => return Err(not_found(&concept)),
                _ => return Err(not_found(&id)),
            };
            // Notes, groups and plain connections show no concept.
            let old = slot.as_mut().map(|s| std::mem::replace(s, concept.clone())).ok_or_else(|| not_found(&id))?;
            ix.set_shown(&id, &old, &concept);
            Ok(Op::SetConcept { id, concept: old })
        }
        Op::MoveConnectionEnd { id, source_end, object, index } => {
            // In a damaged file a connection can end at nothing. It cannot go back there, so it stays.
            let (_, _, c) = Indexed { model: &*model, index: &*ix }.connection(&id).ok_or_else(|| not_found(&id))?;
            let old = if source_end { &c.source } else { &c.target };
            if !matches!(ix.kind(old), Some(Kind::Object | Kind::Connection)) {
                return Err(not_found(old));
            }
            if source_end {
                // The new source is a figure or a connection; either way the connection goes into the
                // list of the figure that owns it (connections from connections are kept flat, see io.rs).
                let new_owner = connection_owner(Indexed { model: &*model, index: &*ix }, &object).ok_or_else(|| not_found(&object))?;
                let Some((Kind::Connection, Spot::Object(o), old_at)) = ix.slot_mut(model, &id) else { return Err(not_found(&id)) };
                // Take the connection, and the connections starting on it, out of its owner's list.
                let mut subtree: HashSet<String> = HashSet::from([id.clone()]);
                while let Some(c) = o.source_connections.iter().find(|c| !subtree.contains(&c.common.id) && subtree.contains(&c.source)) {
                    subtree.insert(c.common.id.clone());
                }
                let mut c = o.source_connections.remove(old_at);
                let (nested, rest): (Vec<Connection>, Vec<Connection>) =
                    std::mem::take(&mut o.source_connections).into_iter().partition(|c| subtree.contains(&c.common.id));
                o.source_connections = rest;
                let old_source = std::mem::replace(&mut c.source, object.clone());
                let moved: Vec<String> = std::iter::once(&c).chain(&nested).map(|c| c.common.id.clone()).collect();
                let o = object_mut(model, ix, &new_owner).ok_or_else(|| not_found(&new_owner))?;
                let at = index.unwrap_or(o.source_connections.len()).min(o.source_connections.len());
                o.source_connections.splice(at..at, std::iter::once(c).chain(nested));
                nest_connections(&mut o.source_connections);
                let at = o.source_connections.iter().position(|c| c.common.id == id).expect("just inserted");
                for (k, m) in moved.iter().enumerate() {
                    ix.moved(m, &new_owner, at + k);
                }
                Ok(Op::MoveConnectionEnd { id, source_end, object: old_source, index: Some(old_at) })
            } else {
                if !matches!(ix.kind(&object), Some(Kind::Object | Kind::Connection)) {
                    return Err(not_found(&object));
                }
                let Some(Spot::Connection(c)) = ix.spot_mut(model, &id) else { return Err(not_found(&id)) };
                let old = std::mem::replace(&mut c.target, object.clone());
                let old_at = target_list_mut(model, ix, &old).and_then(|l| {
                    let at = l.iter().position(|t| *t == id)?;
                    l.remove(at);
                    Some(at)
                });
                let list = target_list_mut(model, ix, &object).ok_or_else(|| not_found(&object))?;
                let at = index.unwrap_or(list.len()).min(list.len());
                list.insert(at, id.clone());
                Ok(Op::MoveConnectionEnd { id, source_end, object: old, index: old_at })
            }
        }
        Op::InsertFolder { parent, index, folder } => {
            // The parent is a folder, or the model for a top-level folder (model diff, 49).
            let id = folder.common.id.clone();
            let list = match ix.spot_mut(model, &parent) {
                Some(Spot::Folder(f)) => &mut f.folders,
                Some(Spot::Model(m)) => &mut m.folders,
                _ => return Err(not_found(&parent)),
            };
            let at = index.unwrap_or(list.len()).min(list.len());
            list.insert(at, *folder);
            ix.add_folder(&list[at], &parent, at);
            Ok(Op::RemoveFolder { id })
        }
        Op::RemoveFolder { id } => {
            // Commands never remove a top-level folder (`delete_folder` refuses); a model diff may.
            let (parent, list, at) = match ix.slot_mut(model, &id) {
                Some((Kind::Folder, Spot::Folder(f), at)) => (f.common.id.clone(), &mut f.folders, at),
                Some((Kind::Folder, Spot::Model(m), at)) => (m.common.id.clone(), &mut m.folders, at),
                _ => return Err(not_found(&id)),
            };
            let folder = list.remove(at);
            ix.remove_folder(&folder);
            Ok(Op::InsertFolder { parent, index: Some(at), folder: Box::new(folder) })
        }
        Op::SetFeature { id, name, value } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = put_feature(c, &name, value);
            Ok(Op::SetFeature { id, name, value: old })
        }
        Op::SetAttr { id, key, value } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = put_attr(c, &key, value);
            Ok(Op::SetAttr { id, key, value: old })
        }
        Op::MoveItem { id, folder, index } => {
            let Some((kind, Spot::Folder(f), old_index)) = ix.slot_mut(model, &id) else { return Err(not_found(&id)) };
            if !matches!(kind, Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other) || ix.kind(&folder) != Some(Kind::Folder) {
                return Err(not_found(&folder));
            }
            let old_folder = f.common.id.clone();
            let item = f.items.remove(old_index);
            let Some(Spot::Folder(t)) = ix.spot_mut(model, &folder) else { unreachable!("folder checked above") };
            let at = index.unwrap_or(t.items.len()).min(t.items.len());
            t.items.insert(at, item);
            ix.moved(&id, &folder, at);
            Ok(Op::MoveItem { id, folder: old_folder, index: Some(old_index) })
        }
        Op::MoveFolder { id, parent, index } => {
            let to_model = parent == model.common.id;
            if ix.kind(&id) != Some(Kind::Folder) || !(to_model || ix.kind(&parent) == Some(Kind::Folder)) || ix.is_within(&parent, &id) {
                return Err(not_found(&parent));
            }
            let (old_parent, folder, old_index) = match ix.slot_mut(model, &id) {
                Some((_, Spot::Folder(f), at)) => (f.common.id.clone(), f.folders.remove(at), at),
                Some((_, Spot::Model(m), at)) => (m.common.id.clone(), m.folders.remove(at), at),
                _ => return Err(not_found(&id)),
            };
            let list = match ix.spot_mut(model, &parent) {
                Some(Spot::Folder(f)) => &mut f.folders,
                Some(Spot::Model(m)) => &mut m.folders,
                _ => unreachable!("parent checked above"),
            };
            let at = index.unwrap_or(list.len()).min(list.len());
            list.insert(at, folder);
            ix.moved(&id, &parent, at);
            Ok(Op::MoveFolder { id, parent: old_parent, index: Some(old_index) })
        }
        Op::SetTargetConnections { id, ids } => {
            let list = target_list_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(list, ids);
            Ok(Op::SetTargetConnections { id, ids: old })
        }
        Op::SetAttrs { id, attrs } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(&mut c.extra_attrs, attrs);
            Ok(Op::SetAttrs { id, attrs: old })
        }
        Op::SetExtraChildren { id, children } => {
            let c = common_mut(model, ix, &id).ok_or_else(|| not_found(&id))?;
            let old = std::mem::replace(&mut c.extra_children, children);
            Ok(Op::SetExtraChildren { id, children: old })
        }
        Op::SetImage { path, bytes } => {
            let old = match bytes {
                Some(b) => model.images.insert(path.clone(), b),
                None => model.images.remove(&path),
            };
            Ok(Op::SetImage { path, bytes: old })
        }
        Op::SetModelVersion { version } => {
            let old = std::mem::replace(&mut model.version, version);
            Ok(Op::SetModelVersion { version: old })
        }
    }
}

/// Apply ops in order; on failure undo the ones already applied. Returns the inverses in apply order.
fn run(model: &mut Model, ix: &mut ModelIndex, ops: Vec<Op>) -> Result<Vec<Op>, EditError> {
    let mut inverses = Vec::with_capacity(ops.len());
    for op in ops {
        match apply(model, ix, op) {
            Ok(inv) => inverses.push(inv),
            Err(e) => {
                for inv in inverses.into_iter().rev() {
                    apply(model, ix, inv).expect("rollback of a just-applied op cannot fail");
                }
                return Err(e);
            }
        }
    }
    Ok(inverses)
}

// ───────────────────────── ids ─────────────────────────

/// Archi-style ids (`id-` + 32 hex chars, `UUIDFactory.createID`). Seeded by the caller
/// (crypto random in the browser, fixed in tests) so the core needs no OS randomness.
#[derive(Debug, Clone)]
pub struct IdGen(u64);

impl IdGen {
    pub fn new(seed: u64) -> Self {
        IdGen(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn next_id(&mut self) -> String {
        format!("id-{:016x}{:016x}", self.next_u64(), self.next_u64())
    }
}

/// A new empty model as Archi creates it (`IArchimateModel.setDefaults`): the nine top-level
/// folders, no views. Oracle: tests/fixtures/exchange/csv-import-new.archimate.
pub fn empty_model(ids: &mut IdGen, name: Option<&str>) -> Model {
    const FOLDERS: [(&str, &str); 9] = [
        ("Strategy", "strategy"),
        ("Business", "business"),
        ("Application", "application"),
        ("Technology & Physical", "technology"),
        ("Motivation", "motivation"),
        ("Implementation & Migration", "implementation_migration"),
        ("Other", "other"),
        ("Relations", "relations"),
        ("Views", "diagrams"),
    ];
    Model {
        common: Common { id: ids.next_id(), name: name.map(str::to_string), ..Default::default() },
        version: Some("5.0.0".into()),
        purpose: None,
        folders: FOLDERS
            .iter()
            .map(|(name, kind)| Folder {
                common: Common { id: ids.next_id(), name: Some(name.to_string()), ..Default::default() },
                kind: Some(kind.to_string()),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

// ───────────────────────── editor ─────────────────────────

/// A connection with the reference points (`a1`, `a2`) its bendpoints are relative to.
type BendpointFrame = (Connection, (i32, i32), (i32, i32));

#[derive(Debug, Clone)]
struct Transaction {
    label: String,
    /// Ops to apply, in reverse order, to step back (undo stack) or forward again (redo stack);
    /// shared with the log's `inverse`.
    ops: Arc<Vec<Op>>,
    /// The logged transaction that last applied it.
    seq: u64,
}

/// Result of a command that created things.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Created {
    /// Model concept (element or relationship) id, if one was created.
    pub concept: Option<String>,
    /// Diagram object or connection id.
    pub diagram: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct History {
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub dirty: bool,
}

pub struct Editor {
    model: Model,
    /// Id index of `model`, kept up to date by every op (`crate::index`).
    index: ModelIndex,
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    /// `undo.len()` at the last save (`CommandStack.markSaveLocation`); `None` = unreachable.
    save_point: Option<usize>,
    /// The version last saved (opened counts as saved); `None` when it is not known.
    saved_version: Option<u64>,
    ids: IdGen,
    /// Every committed change in order (`edit/log.rs`, backlog 47).
    log: Vec<LoggedTransaction>,
    /// The version the model had when this editor took it over (a restored working copy, 52):
    /// the log continues after it.
    base_version: u64,
    /// Who the changes are logged for: a local name until accounts exist (71).
    author: String,
    /// Time for the log, milliseconds since 1970.
    clock: fn() -> i64,
    /// Transaction ids, apart from model ids so logging does not change them.
    tx_ids: IdGen,
    /// The command being executed and the id generator state it started from.
    pending: Option<(Command, u64)>,
    /// Live collaboration (`edit/collab.rs`): each command starts its own id stream, drawn from
    /// here, so re-running it on a changed model can never reuse another command's ids.
    fresh_ids: Option<IdGen>,
    /// Keep the undo and redo stacks; off in collaboration, where undo is per user (`sync`).
    local_undo: bool,
    /// While a restore from the history runs (`Command::Restore`, 24c): the version whose
    /// change it sets back, and its undo label.
    restoring: Option<(u64, &'static str)>,
    /// The newest transaction that ran a patch, and how many objects it left out (`edit/patch.rs`).
    left_out: (u64, usize),
    /// The largest message the shared model's server takes, in bytes (`edit/patch.rs`).
    message_limit: Option<usize>,
    /// Ids that were repaired in what came in, until someone asks ([`Editor::take_repairs`]).
    repaired: Vec<RepairedId>,
}

fn no_clock() -> i64 {
    0
}

impl Editor {
    /// An editor for `model`. Ids that are missing or there twice are repaired first ([`ids`]).
    pub fn new(mut model: Model, seed: u64) -> Self {
        let mut index = ModelIndex::build(&model);
        if index.is_ambiguous() {
            ids::repair(&mut model, Keep::Last);
            index = ModelIndex::build(&model);
        }
        let repaired = std::mem::take(&mut model.repaired.0);
        Editor {
            model,
            index,
            undo: Vec::new(),
            redo: Vec::new(),
            save_point: Some(0),
            saved_version: Some(0),
            ids: IdGen::new(seed),
            log: Vec::new(),
            base_version: 0,
            author: "local".into(),
            clock: no_clock,
            tx_ids: IdGen::new(seed.rotate_left(29) ^ 0x7478),
            pending: None,
            fresh_ids: None,
            local_undo: true,
            restoring: None,
            left_out: (0, 0),
            message_limit: None,
            repaired,
        }
    }

    /// The ids that were repaired in the model this editor opened, and since then in what was
    /// imported, restored or given back by a script. Each is told once.
    pub fn take_repairs(&mut self) -> Vec<RepairedId> {
        std::mem::take(&mut self.repaired)
    }

    /// `imported` came in after version `before`, with the ids that were repaired in it. Nothing to
    /// tell if it changed nothing.
    pub(crate) fn note_repairs(&mut self, imported: &Model, before: u64) {
        if self.version() != before {
            self.repaired.extend(imported.repaired.0.iter().cloned());
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The model with its id index, for lookups by id that do not walk the model.
    pub fn indexed(&self) -> Indexed<'_> {
        Indexed { model: &self.model, index: &self.index }
    }

    /// Archi's relationship rules on the open model, using the editor's index.
    pub fn rules(&self) -> Rules<'_> {
        Rules::indexed(self.indexed())
    }

    /// Differences between the index the ops keep up to date and one built from scratch; empty
    /// when all is well (for tests).
    #[doc(hidden)]
    pub fn index_mismatches(&self) -> Vec<String> {
        self.index.mismatches(&ModelIndex::build(&self.model))
    }

    pub fn history(&self) -> History {
        History {
            undo: self.undo.last().map(|t| t.label.clone()),
            redo: self.redo.last().map(|t| t.label.clone()),
            dirty: self.save_point != Some(self.undo.len()),
        }
    }

    pub fn mark_saved(&mut self) {
        self.save_point = Some(self.undo.len());
        self.saved_version = Some(self.version());
    }

    fn commit(&mut self, label: &str, ops: Vec<Op>) -> Result<(), EditError> {
        self.commit_staged(label, ops, |_, _| Ok(Vec::new()))
    }

    /// One transaction in two stages: `then` sees the model with `first` applied (like Archi's
    /// lazily built compound commands, e.g. ARM after the move). Either stage failing rolls back both.
    fn commit_staged(
        &mut self,
        label: &str,
        first: Vec<Op>,
        then: impl FnOnce(Indexed<'_>, &mut IdGen) -> Result<Vec<Op>, EditError>,
    ) -> Result<(), EditError> {
        if first.is_empty() {
            return Err(EditError::Empty);
        }
        let mut applied = first.clone();
        let mut inverses = run(&mut self.model, &mut self.index, first)?;
        let more = then(Indexed { model: &self.model, index: &self.index }, &mut self.ids);
        match more.and_then(|ops| {
            applied.extend(ops.iter().cloned());
            run(&mut self.model, &mut self.index, ops)
        }) {
            Ok(more) => inverses.extend(more),
            Err(e) => {
                for inv in inverses.into_iter().rev() {
                    apply(&mut self.model, &mut self.index, inv).expect("rollback of a just-applied op cannot fail");
                }
                return Err(e);
            }
        }
        let label = self.restoring.map_or(label, |(_, restore)| restore);
        self.finish(label, TxKind::Do, applied, inverses);
        Ok(())
    }

    /// Log ops that were just applied and make them the newest undo step.
    fn finish(&mut self, label: &str, kind: TxKind, applied: Vec<Op>, inverses: Vec<Op>) {
        let inverses = Arc::new(inverses);
        let seq = self.record(label, kind, None, applied, inverses.clone());
        if !self.local_undo {
            return;
        }
        self.undo.push(Transaction { label: label.to_string(), ops: inverses, seq });
        // A save point in the discarded redo branch can never be reached again.
        if self.save_point.is_some_and(|p| p >= self.undo.len()) {
            self.save_point = None;
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) -> Option<String> {
        let tx = self.undo.pop()?;
        let applied: Vec<Op> = tx.ops.iter().rev().cloned().collect();
        let ops = Arc::new(run(&mut self.model, &mut self.index, applied.clone()).expect("undo of a committed transaction"));
        let seq = self.record(&tx.label, TxKind::Undo, Some(tx.seq), applied, ops.clone());
        self.redo.push(Transaction { label: tx.label.clone(), ops, seq });
        Some(tx.label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let tx = self.redo.pop()?;
        let applied: Vec<Op> = tx.ops.iter().rev().cloned().collect();
        let ops = Arc::new(run(&mut self.model, &mut self.index, applied.clone()).expect("redo of an undone transaction"));
        let seq = self.record(&tx.label, TxKind::Redo, Some(tx.seq), applied, ops.clone());
        self.undo.push(Transaction { label: tx.label.clone(), ops, seq });
        Some(tx.label)
    }

    fn top_folder(&self, kind: &str) -> Result<String, EditError> {
        top_folder(&self.model, kind)
    }

    /// Diagram id of a container (view or diagram object) that Archi lets you drop into: the view,
    /// a Group, or an ArchiMate element figure other than a Junction.
    fn container_view(&self, parent: &str) -> Result<String, EditError> {
        let at = self.indexed();
        if at.diagram(parent).is_some() {
            return Ok(parent.to_string());
        }
        let invalid = || EditError::InvalidParent { id: parent.to_string() };
        let (d, o) = at.object(parent).ok_or_else(invalid)?;
        let ok = match o.kind.as_str() {
            "Group" => true,
            "DiagramObject" => o.archimate_element.as_deref().and_then(|e| at.element(e)).is_some_and(|e| e.kind != "Junction"),
            _ => false,
        };
        if ok {
            Ok(d.common.id.clone())
        } else {
            Err(invalid())
        }
    }

    fn diagram(&self, id: &str) -> Result<&Diagram, EditError> {
        self.indexed().diagram(id).ok_or_else(|| EditError::NotFound { id: id.to_string() })
    }

    /// A figure for an element as `ArchimateDiagramModelFactory.createDiagramModelArchimateObject`
    /// makes it (palette, Magic Connector, tree drop, jArchi `view.add`): the default size unless
    /// given, and the type's default text alignment (left for a Grouping, centre = unset otherwise).
    fn new_object(&mut self, element_id: &str, kind: &str, x: i32, y: i32, size: Option<(i32, i32)>) -> DiagramObject {
        let (w, h) = size.unwrap_or_else(|| catalog::default_size(kind));
        let extra_attrs = if kind == "Grouping" { vec![("textAlignment".into(), "1".into())] } else { Vec::new() };
        DiagramObject {
            common: Common { id: self.ids.next_id(), extra_attrs, ..Default::default() },
            kind: "DiagramObject".into(),
            archimate_element: Some(element_id.to_string()),
            bounds: Some(Bounds { x, y, width: w, height: h }),
            ..Default::default()
        }
    }

    /// New element in its default folder, placed on a view (`parent` = view id or a diagram object
    /// to nest into; coordinates are relative to it). Like Archi's palette create, including ARM:
    /// `relation` is the type picked in the nesting dialog (parent -> new element), if any.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cmd_create_element(
        &mut self,
        parent: &str,
        kind: &str,
        name: &str,
        x: i32,
        y: i32,
        size: Option<(i32, i32)>,
        relation: Option<&str>,
    ) -> Result<Created, EditError> {
        let t = catalog::element_type(kind).ok_or_else(|| EditError::UnknownType { kind: kind.to_string() })?;
        let folder = self.top_folder(t.folder)?;
        self.container_view(parent)?;
        let element = Element {
            common: Common { id: self.ids.next_id(), name: (!name.is_empty() || kind != "Junction").then(|| name.to_string()), ..Default::default() },
            kind: kind.to_string(),
        };
        let element_id = element.common.id.clone();
        let object = self.new_object(&element_id, kind, x, y, size);
        let created = Created { concept: Some(element_id), diagram: object.common.id.clone() };
        let child = vec![created.diagram.clone()];
        let chosen: Vec<(String, String)> = relation.map(|k| (created.diagram.clone(), k.to_string())).into_iter().collect();
        self.commit_staged(
            &format!("New {}", spaced(kind)),
            vec![
                Op::InsertItem { folder, index: None, item: Item::Element(Box::new(element)) },
                Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) },
            ],
            |at, ids| arm_ops(at, ids, parent, &child, &chosen, &mut Vec::new()),
        )?;
        Ok(created)
    }

    /// Put an existing element on a view (drag from the model tree). Nested into an element, ARM
    /// applies as in [`Editor::create_element`].
    pub(crate) fn cmd_add_to_view(&mut self, parent: &str, element_id: &str, x: i32, y: i32, relation: Option<&str>) -> Result<Created, EditError> {
        let kind = self.indexed().element(element_id).map(|e| e.kind.clone()).ok_or_else(|| EditError::NotFound { id: element_id.to_string() })?;
        self.container_view(parent)?;
        let object = self.new_object(element_id, &kind, x, y, None);
        let created = Created { concept: None, diagram: object.common.id.clone() };
        let child = vec![created.diagram.clone()];
        let chosen: Vec<(String, String)> = relation.map(|k| (created.diagram.clone(), k.to_string())).into_iter().collect();
        self.commit_staged("Add to View", vec![Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) }], |at, ids| {
            arm_ops(at, ids, parent, &child, &chosen, &mut Vec::new())
        })?;
        Ok(created)
    }

    /// Drag diagram objects into another container or out onto the view (Archi's reparent,
    /// `AddObjectCommand`): each goes to the end of `parent`'s children at `(x, y)` relative to it,
    /// keeping its size, connections and nested objects. Inside a container, negative coordinates
    /// become 0. Objects already in `parent` are just moved.
    ///
    /// If `parent` is an ArchiMate element, ARM follows in the same undo step: `relations` are the
    /// types picked in the nesting dialog as `(child object, relationship type)` (see
    /// [`Editor::nesting_options`]); connections for existing relationships are added as Archi does.
    /// Returns the relationships created.
    pub(crate) fn cmd_nest(&mut self, parent: &str, moves: &[(String, i32, i32)], relations: &[(String, String)]) -> Result<Vec<Created>, EditError> {
        let view = self.container_view(parent)?;
        let into_object = view != parent;
        let mut first = Vec::new();
        let mut reparented = Vec::new();
        let at = self.indexed();
        for (id, x, y) in moves {
            let (d, o) = at.object(id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            if d.common.id != view || self.index.is_within(parent, id) {
                return Err(EditError::InvalidParent { id: parent.to_string() });
            }
            let b = o.bounds.unwrap_or_default();
            let (x, y) = if into_object { ((*x).max(0), (*y).max(0)) } else { (*x, *y) };
            if at.parent(id) != Some(parent) {
                first.push(Op::MoveObject { id: id.clone(), parent: parent.to_string(), index: None });
                reparented.push(id.clone());
            }
            first.push(Op::SetBounds { id: id.clone(), bounds: Some(Bounds { x, y, ..b }) });
        }
        let mut created = Vec::new();
        self.commit_staged("Move", first, |at, ids| arm_ops(at, ids, parent, &reparented, relations, &mut created))?;
        Ok(created)
    }

    /// For the nesting dialog: per element to be nested into `parent` (a diagram object), the
    /// relationship types ARM offers, parent -> child, in Archi's order. Pairs with nothing to offer are left out.
    pub fn nesting_options(&self, parent: &str, child_elements: &[String]) -> Vec<(String, Vec<&'static str>)> {
        let at = self.indexed();
        let Some(pe) = at.object(parent).and_then(|(_, o)| o.archimate_element.clone()) else {
            return Vec::new();
        };
        child_elements.iter().map(|ce| (ce.clone(), arm::offered_kinds(at, &pe, ce))).filter(|(_, kinds)| !kinds.is_empty()).collect()
    }

    /// As [`Editor::nesting_options`] for a new element of type `kind` (palette create).
    pub fn nesting_options_for_new(&self, parent: &str, kind: &str) -> Vec<&'static str> {
        let at = self.indexed();
        match at.object(parent).and_then(|(_, o)| o.archimate_element.clone()) {
            Some(pe) => arm::offered_kinds_for_new(at, &pe, kind),
            None => Vec::new(),
        }
    }

    /// New relationship + connection between two diagram objects of `view`, validated with Archi's
    /// rules (the connection-policy check). Either end may be a relationship's connection (a
    /// relationship to or from a relationship, e.g. an association to an access); a connection that
    /// starts on a connection is kept in the list of the figure owning that connection.
    pub(crate) fn cmd_create_connection(&mut self, view: &str, source_object: &str, target_object: &str, kind: &str) -> Result<Created, EditError> {
        self.diagram(view)?;
        let at = self.indexed();
        let element_of = |id: &str| -> Result<String, EditError> {
            at.object(id)
                .filter(|(d, _)| d.common.id == view)
                .and_then(|(_, o)| o.archimate_element.clone())
                .ok_or_else(|| EditError::NotFound { id: id.to_string() })
        };
        let relationship_of =
            |id: &str| -> Option<String> { at.connection(id).filter(|(cd, _, _)| cd.common.id == view).and_then(|(_, _, c)| c.archimate_relationship.clone()) };
        let source = element_of(source_object).or_else(|e| relationship_of(source_object).ok_or(e))?;
        let target = element_of(target_object).or_else(|e| relationship_of(target_object).ok_or(e))?;
        let owner = connection_owner(at, source_object).ok_or_else(|| EditError::NotFound { id: source_object.to_string() })?;
        self.rules().check(&source, &target, kind).map_err(|violation| EditError::NotAllowed { violation })?;

        let folder = self.top_folder(FOLDER_RELATIONS)?;
        let relationship = Relationship { common: Common { id: self.ids.next_id(), ..Default::default() }, kind: kind.to_string(), source, target };
        let connection = arm::new_connection(&mut self.ids, source_object, target_object, &relationship.common.id);
        let created = Created { concept: Some(relationship.common.id.clone()), diagram: connection.common.id.clone() };
        self.commit(
            &format!("New {}", spaced(kind.trim_end_matches("Relationship"))),
            vec![
                Op::InsertItem { folder, index: None, item: Item::Relationship(Box::new(relationship)) },
                Op::InsertConnection { owner, index: None, target_index: None, connection: Box::new(connection) },
            ],
        )?;
        Ok(created)
    }

    /// Move and/or resize diagram objects in one undo step. Bounds are relative to the parent.
    pub(crate) fn cmd_set_bounds(&mut self, changes: &[(String, Bounds)]) -> Result<(), EditError> {
        let label = if changes.iter().all(|(id, b)| self.current_bounds(id).is_some_and(|old| old.width == b.width && old.height == b.height)) {
            "Move"
        } else {
            "Resize"
        };
        let ops = changes.iter().map(|(id, b)| Op::SetBounds { id: id.clone(), bounds: Some(*b) }).collect();
        self.commit(label, ops)
    }

    fn current_bounds(&self, id: &str) -> Option<Bounds> {
        self.indexed().object(id).and_then(|(_, o)| o.bounds)
    }

    /// Rename any object with an id (model, folder, concept, view, diagram object, connection).
    /// An empty name is unset, as EMF writes it.
    pub(crate) fn cmd_rename(&mut self, id: &str, name: &str) -> Result<(), EditError> {
        // `RenameCommandHandler.canRename`: top-level folders keep their names.
        if self.model.folders.iter().any(|f| f.common.id == id) {
            return Err(EditError::NotRenamable { id: id.to_string() });
        }
        // `DiagramModelReference.setName`: a view reference has no name of its own, its view gets it.
        let view = self.indexed().object(id).and_then(|(_, o)| crate::view::referenced_view(o)).map(str::to_string);
        if view.as_deref().is_some_and(|v| self.indexed().kind(v) != Some(Kind::Diagram)) {
            return Err(EditError::NotRenamable { id: id.to_string() });
        }
        self.commit("Rename", vec![Op::SetName { id: view.unwrap_or_else(|| id.to_string()), name: non_empty(name) }])
    }

    /// Set a view's viewpoint (`""` = none). Archi's label: "Set Viewpoint" (ViewpointSection).
    pub(crate) fn cmd_set_viewpoint(&mut self, view: &str, viewpoint: &str) -> Result<(), EditError> {
        self.diagram(view)?;
        self.commit("Viewpoint", vec![Op::SetViewpoint { id: view.to_string(), viewpoint: non_empty(viewpoint) }])
    }

    pub(crate) fn cmd_set_documentation(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        self.commit("Documentation", vec![Op::SetDocumentation { id: id.to_string(), documentation: non_empty(text) }])
    }

    pub(crate) fn cmd_set_purpose(&mut self, text: &str) -> Result<(), EditError> {
        self.commit("Purpose", vec![Op::SetPurpose { purpose: non_empty(text) }])
    }

    pub fn properties(&self, id: &str) -> Result<Vec<Property>, EditError> {
        self.indexed().common(id).map(|c| c.properties.clone()).ok_or_else(|| EditError::NotFound { id: id.to_string() })
    }

    /// `expected`: the entries (position, property) the sender saw; if one of them is no longer
    /// there, the command is refused with `Changed` instead of changing another entry.
    fn change_properties(
        &mut self,
        id: &str,
        label: &str,
        expected: &[(usize, &Property)],
        f: impl FnOnce(&mut Vec<Property>) -> bool,
    ) -> Result<(), EditError> {
        let mut props = self.properties(id)?;
        if expected.iter().any(|(i, e)| props.get(*i) != Some(*e)) {
            return Err(EditError::Changed { id: id.to_string() });
        }
        if !f(&mut props) {
            return Err(EditError::Empty);
        }
        self.commit(label, vec![Op::SetProperties { id: id.to_string(), properties: props }])
    }

    /// Archi's `NewPropertyCommand`: insert at `index` (`None` or out of range = append).
    pub(crate) fn cmd_add_property(&mut self, id: &str, index: Option<usize>, key: &str, value: &str) -> Result<(), EditError> {
        self.change_properties(id, "New Property", &[], |p| {
            let at = index.filter(|i| *i <= p.len()).unwrap_or(p.len());
            p.insert(at, Property { key: non_empty(key), value: non_empty(value) });
            true
        })
    }

    /// Archi's `RemovePropertyCommand`s for the given positions.
    pub(crate) fn cmd_remove_properties(&mut self, id: &str, indices: &[usize], expected: Option<&[Property]>) -> Result<(), EditError> {
        let expected: Vec<(usize, &Property)> = expected.map(|e| indices.iter().copied().zip(e).collect()).unwrap_or_default();
        self.change_properties(id, "Remove Property", &expected, |p| {
            let before = p.len();
            let mut i = 0;
            p.retain(|_| {
                i += 1;
                !indices.contains(&(i - 1))
            });
            p.len() != before
        })
    }

    pub(crate) fn cmd_set_property_key(&mut self, id: &str, index: usize, key: &str, expected: Option<&Property>) -> Result<(), EditError> {
        let expected: Vec<(usize, &Property)> = expected.map(|e| (index, e)).into_iter().collect();
        self.change_properties(id, "Set Property Name", &expected, |p| match p.get_mut(index) {
            Some(prop) if prop.key != non_empty(key) => {
                prop.key = non_empty(key);
                true
            }
            _ => false,
        })
    }

    pub(crate) fn cmd_set_property_value(&mut self, id: &str, index: usize, value: &str, expected: Option<&Property>) -> Result<(), EditError> {
        let expected: Vec<(usize, &Property)> = expected.map(|e| (index, e)).into_iter().collect();
        self.change_properties(id, "Set Property Value", &expected, |p| match p.get_mut(index) {
            Some(prop) if prop.value != non_empty(value) => {
                prop.value = non_empty(value);
                true
            }
            _ => false,
        })
    }

    /// Archi's `MovePropertyCommand`.
    pub(crate) fn cmd_move_property(&mut self, id: &str, from: usize, to: usize, expected: Option<&Property>) -> Result<(), EditError> {
        let expected: Vec<(usize, &Property)> = expected.map(|e| (from, e)).into_iter().collect();
        self.change_properties(id, "Move Property", &expected, |p| {
            if from >= p.len() || to >= p.len() || from == to {
                return false;
            }
            let prop = p.remove(from);
            p.insert(to, prop);
            true
        })
    }

    // ── bendpoints (ManualBendpointEditPolicy; knowledge/archi-internals/diagram-model.md §6) ──

    /// Connection and the reference points (`a1`, `a2`) of its ends: the centres of the source and
    /// target figures' absolute bounds, integer division as in Draw2d.
    fn bendpoint_frame(&self, connection: &str) -> Result<BendpointFrame, EditError> {
        let not_found = || EditError::NotFound { id: connection.to_string() };
        let (d, _, c) = self.indexed().connection(connection).ok_or_else(not_found)?;
        // Connections ending on connections: not supported yet (as in view.rs).
        let s = absolute_bounds(d, &c.source).ok_or_else(not_found)?;
        let t = absolute_bounds(d, &c.target).ok_or_else(not_found)?;
        let centre = |b: Bounds| (b.x + b.width / 2, b.y + b.height / 2);
        Ok((c.clone(), centre(s), centre(t)))
    }

    fn change_bendpoints(
        &mut self,
        connection: &str,
        label: &str,
        f: impl FnOnce(&mut Vec<Bendpoint>, &dyn Fn(i32, i32) -> Bendpoint) -> bool,
    ) -> Result<(), EditError> {
        let (c, a1, a2) = self.bendpoint_frame(connection)?;
        let make = move |x: i32, y: i32| Bendpoint { start_x: x - a1.0, start_y: y - a1.1, end_x: x - a2.0, end_y: y - a2.1 };
        let mut points = c.bendpoints.clone();
        if !f(&mut points, &make) {
            return Err(EditError::Empty);
        }
        self.commit(label, vec![Op::SetBendpoints { id: connection.to_string(), bendpoints: points }])
    }

    /// `CreateBendpointCommand`: a new bendpoint at absolute view position `(x, y)`, inserted at `index`.
    pub(crate) fn cmd_create_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Create Bendpoint", |p, make| {
            let at = index.min(p.len());
            p.insert(at, make(x, y));
            true
        })
    }

    /// `MoveBendpointCommand`: bendpoint `index` to absolute view position `(x, y)`.
    pub(crate) fn cmd_move_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Move Bendpoint", |p, make| match p.get_mut(index) {
            Some(bp) => {
                *bp = make(x, y);
                true
            }
            None => false,
        })
    }

    /// `DeleteBendpointCommand`.
    pub(crate) fn cmd_delete_bendpoint(&mut self, connection: &str, index: usize) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Remove Bendpoint", |p, _| {
            if index >= p.len() {
                return false;
            }
            p.remove(index);
            true
        })
    }

    /// Straighten a connection (all bendpoints removed in one step).
    pub(crate) fn cmd_clear_bendpoints(&mut self, connection: &str) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Remove Bendpoints", |p, _| {
            let had = !p.is_empty();
            p.clear();
            had
        })
    }

    /// Archi's "Import Model…": merge `imported` into this model, one undo step (in a shared model
    /// the command [`Command::ApplyPatch`], which may be refused as [`EditError::TooLarge`]).
    pub fn import_model(
        &mut self,
        imported: &Model,
        opts: crate::importer::ImportOptions,
    ) -> Result<Vec<crate::importer::Status>, crate::importer::ImportError> {
        let (merged, status) = crate::importer::import_model(&self.model, imported, opts)?;
        let before = self.version();
        self.replace("Import Model", merged)?;
        self.note_repairs(imported, before);
        Ok(status)
    }

    /// Random bits for the ids an import makes (a stream of its own, as each command has).
    pub(crate) fn id_seed(&mut self) -> u64 {
        self.fresh_id_stream();
        self.ids.fresh_state()
    }

    /// Archi's CSV import into this model, one undo step (as [`Editor::import_model`]).
    pub fn import_csv(&mut self, files: &crate::csv_import::CsvFiles) -> Result<Vec<crate::importer::Status>, crate::csv_import::CsvError> {
        self.fresh_id_stream();
        let (merged, status) = crate::csv_import::import_csv(&self.model, files, &mut self.ids)?;
        self.replace("Import CSV", merged)?;
        Ok(status)
    }

    /// Make the model equal to `model` in one undo step (imports, merges), committing
    /// the ops of the difference (`diff`, backlog 49), so history and sync see what changed and
    /// undo keeps no copy of the whole model. No step if nothing changed, or if a shared model
    /// refuses it ([`Editor::replace`] says why).
    pub fn replace_with(&mut self, label: &str, model: Model) {
        let _ = self.replace(label, model);
    }

    /// Go back to a kept state of this model (a release, story 56), images included, in one undo step.
    /// `false`: the model is in that state already. Refused without a change when `state` is another
    /// model.
    pub fn restore_state(&mut self, label: &str, state: Model) -> Result<bool, EditError> {
        let before = self.version();
        self.replace(label, state)?;
        Ok(self.version() != before)
    }

    /// Appearance of diagram objects/connections (Archi's Appearance tab: fill colour, gradient,
    /// opacity, line colour / width / opacity / style, icon colour, text alignment and position,
    /// font and font colour, border colour; the figure type), one undo step. `None`, `""` or the
    /// default value = back to the default, which Archi does not write.
    pub(crate) fn cmd_set_appearance(&mut self, ids: &[String], key: &str, value: Option<&str>) -> Result<(), EditError> {
        let look = appearance(key).ok_or_else(|| EditError::UnknownType { kind: key.to_string() })?;
        let connections = ids.iter().all(|id| self.indexed().kind(id) == Some(Kind::Connection));
        let label = match key {
            "textPosition" if connections => "Connection Text Position",
            "type" if connections => "Connection Line Type",
            _ => look.label,
        };
        let mut ops = Vec::new();
        for id in ids {
            let at = self.indexed();
            let default = match key {
                // `getDefaultFeatureValue(lineStyle)`: dashed for a Grouping, else solid.
                "lineStyle" => {
                    let element = at.object(id).and_then(|(_, o)| o.archimate_element.clone());
                    let grouping = element.and_then(|e| at.element(&e).map(|e| e.kind == "Grouping")).unwrap_or(false);
                    Some(if grouping { "1" } else { "0" })
                }
                // A connection's text position defaults to the middle (`DiagramModelConnection`).
                "textPosition" if at.kind(id) == Some(Kind::Connection) => Some("1"),
                _ => look.default,
            };
            // EMF does not write an attribute equal to its default; Archi's FeatureCommand removes a
            // feature set to its default: both mean "unset".
            let value = value.filter(|v| !v.is_empty() && Some(*v) != default).map(str::to_string);
            ops.push(if look.feature {
                Op::SetFeature { id: id.clone(), name: key.to_string(), value }
            } else {
                Op::SetAttr { id: id.clone(), key: key.to_string(), value }
            });
        }
        self.commit(label, ops)
    }

    /// Delete diagram objects and/or connections from a view; the model is untouched.
    pub(crate) fn cmd_delete_from_view(&mut self, view: &str, ids: &[String]) -> Result<(), EditError> {
        let d = self.diagram(view)?;
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let ops = view_removal_ops(d, |o| selected.contains(o.common.id.as_str()), |c| selected.contains(c.common.id.as_str()));
        self.commit("Delete from View", ops)
    }

    /// Delete concepts from the model with Archi's cascade.
    pub(crate) fn cmd_delete_from_model(&mut self, ids: &[String]) -> Result<(), EditError> {
        let ops = self.model_deletion_ops(ids)?;
        self.commit("Delete", ops)
    }

    /// Ops for deleting concepts with Archi's cascade (relationships recursively, every view
    /// reference), without committing.
    fn model_deletion_ops(&self, ids: &[String]) -> Result<Vec<Op>, EditError> {
        self.deletion_ops(ids, &[])
    }

    /// Ops for deleting concepts with Archi's cascade and views with the view references to them
    /// (`DeleteCommandHandler`), without committing. Each figure or connection is removed once,
    /// also when it shows a deleted concept and is attached to a deleted view reference.
    fn deletion_ops(&self, ids: &[String], deleted_views: &[String]) -> Result<Vec<Op>, EditError> {
        let at = self.indexed();
        let mut concepts: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = Vec::new();
        for id in ids {
            if !at.is_concept(id) {
                return Err(EditError::NotFound { id: id.clone() });
            }
            concepts.insert(id.as_str());
            todo.push(id.as_str());
        }
        // Relationships of deleted concepts, recursively (relationships on relationships).
        while let Some(id) = todo.pop() {
            for r in at.outgoing(id).chain(at.incoming(id)) {
                if concepts.insert(r) {
                    todo.push(r);
                }
            }
        }

        let deleted: HashSet<&str> = deleted_views.iter().map(String::as_str).collect();
        for v in &deleted {
            if at.diagram(v).is_none() {
                return Err(EditError::NotFound { id: v.to_string() });
            }
        }
        let refers =
            |o: &DiagramObject| o.kind == "DiagramModelReference" && o.common.extra_attrs.iter().any(|(k, v)| k == "model" && deleted.contains(v.as_str()));

        // The views showing any of them or referring to a deleted view, in model order.
        let mut views: Vec<_> = concepts.iter().flat_map(|c| at.shown_by(c)).filter_map(|o| at.diagram_of(o)).map(|d| (at.route(&d.common.id), d)).collect();
        if !deleted.is_empty() {
            for d in self.model.diagrams() {
                let mut found = false;
                walk_objects(&d.children, &mut |o| found |= refers(o));
                if found {
                    views.push((at.route(&d.common.id), d));
                }
            }
        }
        views.sort_by(|a, b| a.0.cmp(&b.0));
        views.dedup_by(|a, b| a.1.common.id == b.1.common.id);
        let mut ops = Vec::new();
        for (_, d) in views {
            ops.extend(view_removal_ops(
                d,
                |o| o.archimate_element.as_deref().is_some_and(|e| concepts.contains(e)) || refers(o),
                |c| c.archimate_relationship.as_deref().is_some_and(|r| concepts.contains(r)),
            ));
        }
        // Relationships before elements, so undo re-inserts elements first; each in model order.
        let mut removals: Vec<_> = concepts.iter().map(|id| (at.kind(id) == Some(Kind::Element), at.route(id), *id)).collect();
        removals.sort();
        ops.extend(removals.into_iter().map(|(_, _, id)| Op::RemoveItem { id: id.to_string() }));
        // Then the views, in model order.
        let mut views: Vec<_> = deleted.iter().map(|id| (at.route(id), *id)).collect();
        views.sort();
        ops.extend(views.into_iter().map(|(_, id)| Op::RemoveItem { id: id.to_string() }));
        Ok(ops)
    }
}

/// One appearance setting of figures and connections (Archi's Appearance tab).
struct Look {
    /// Stored as a `<feature>` (`IDiagramModelObject.FEATURE_*`) instead of an attribute.
    feature: bool,
    /// The EMF default, or the FeatureCommand default: setting it removes the value.
    default: Option<&'static str>,
    /// Undo label (Archi's command label for the settings Beam did not have before).
    label: &'static str,
}

/// The keys `SetAppearance` accepts (knowledge/archi-internals/rendering.md §3–§5).
fn appearance(key: &str) -> Option<Look> {
    let attr = |default, label| Some(Look { feature: false, default, label });
    let feature = |default, label| Some(Look { feature: true, default, label });
    match key {
        "fillColor" => attr(None, "Fill Colour"),
        "alpha" => attr(Some("255"), "Change Opacity"),
        "lineColor" => attr(None, "Line Colour"),
        "lineWidth" => attr(Some("1"), "Line Width"),
        "font" => attr(None, "Change Font"),
        "fontColor" => attr(None, "Font Colour"),
        "textAlignment" => attr(Some("2"), "Text Alignment"),
        "textPosition" => attr(Some("0"), "Text Position"),
        "textRelativePosition" => feature(Some("2"), "Connection Text Anchor"),
        "type" => attr(Some("0"), "Figure"),
        "borderColor" => attr(None, "Change Border Colour"),
        "deriveElementLineColor" => feature(Some("true"), "Derive line colour"),
        "lineAlpha" => feature(Some("255"), "Change Opacity"),
        "gradient" => feature(Some("-1"), "Gradient"),
        "lineStyle" => feature(None, "Change Line Style"),
        "iconColor" => feature(None, "Icon Colour"),
        "iconVisible" => feature(Some("0"), "Show Icon"),
        "imageSource" => feature(Some("0"), "Image Source"),
        "imagePosition" => attr(Some("2"), "Icon Position"),
        _ => None,
    }
}

fn top_folder(model: &Model, kind: &str) -> Result<String, EditError> {
    model
        .folders
        .iter()
        .find(|f| f.kind.as_deref() == Some(kind))
        .map(|f| f.common.id.clone())
        .ok_or_else(|| EditError::MissingFolder { folder: kind.to_string() })
}

/// Absolute bounds of a diagram object (bounds are parent-relative; -1 = default size).
fn absolute_bounds(d: &Diagram, id: &str) -> Option<Bounds> {
    fn find(list: &[DiagramObject], id: &str, ox: i32, oy: i32) -> Option<Bounds> {
        list.iter().find_map(|o| {
            let b = o.bounds.unwrap_or_default();
            let (x, y) = (ox + b.x, oy + b.y);
            if o.common.id == id {
                let (dw, dh) = DEFAULT_FIGURE_SIZE;
                Some(Bounds { x, y, width: if b.width < 0 { dw } else { b.width }, height: if b.height < 0 { dh } else { b.height } })
            } else {
                find(&o.children, id, x, y)
            }
        })
    }
    find(&d.children, id, 0, 0)
}

/// ARM for `children` (diagram objects, already in `parent`), in Archi's order: the relationships
/// picked in the dialog (`chosen` = (child, type), each with its connection), then connections for
/// existing relationships. Nothing happens unless `parent` shows an ArchiMate element.
fn arm_ops(
    at: Indexed,
    ids: &mut IdGen,
    parent: &str,
    children: &[String],
    chosen: &[(String, String)],
    created: &mut Vec<Created>,
) -> Result<Vec<Op>, EditError> {
    let element_of = |id: &str| at.object(id).and_then(|(_, o)| o.archimate_element.clone());
    let Some(pe) = element_of(parent) else {
        return match chosen.first() {
            Some((_, kind)) => Err(EditError::NotOffered { kind: kind.clone() }),
            None => Ok(Vec::new()),
        };
    };
    let mut ops = Vec::new();
    for child in children {
        for (_, kind) in chosen.iter().filter(|(c, _)| c == child) {
            let ce = element_of(child).ok_or_else(|| EditError::NotFound { id: child.clone() })?;
            if !arm::offered_kinds(at, &pe, &ce).contains(&kind.as_str()) {
                return Err(EditError::NotOffered { kind: kind.clone() });
            }
            let relationship = Relationship { common: Common { id: ids.next_id(), ..Default::default() }, kind: kind.clone(), source: pe.clone(), target: ce };
            let connection = arm::new_connection(ids, parent, child, &relationship.common.id);
            created.push(Created { concept: Some(relationship.common.id.clone()), diagram: connection.common.id.clone() });
            ops.push(Op::InsertItem { folder: top_folder(at.model, FOLDER_RELATIONS)?, index: None, item: Item::Relationship(Box::new(relationship)) });
            ops.push(Op::InsertConnection { owner: parent.to_string(), index: None, target_index: None, connection: Box::new(connection) });
        }
    }
    if let Some((child, _)) = chosen.iter().find(|(c, _)| !children.contains(c)) {
        return Err(EditError::NotFound { id: child.clone() });
    }
    ops.extend(arm::missing_connections(at, parent, children, ids));
    Ok(ops)
}

/// `BusinessActor` -> `Business Actor` for undo labels.
fn spaced(kind: &str) -> String {
    let mut out = String::new();
    for (i, c) in kind.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

pub(crate) fn walk_objects<'a>(objects: &'a [DiagramObject], f: &mut dyn FnMut(&'a DiagramObject)) {
    for o in objects {
        f(o);
        walk_objects(&o.children, f);
    }
}

/// Ops that remove the selected objects (with their subtrees) and connections from one diagram,
/// plus every connection attached to anything removed, recursively.
fn view_removal_ops(d: &Diagram, select_object: impl Fn(&DiagramObject) -> bool, select_connection: impl Fn(&Connection) -> bool) -> Vec<Op> {
    // Objects to remove: selected ones and their descendants; remember the top-most for the ops.
    let mut removed: HashSet<&str> = HashSet::new();
    let mut tops: Vec<&str> = Vec::new();
    fn mark<'a>(objs: &'a [DiagramObject], inside: bool, sel: &dyn Fn(&DiagramObject) -> bool, removed: &mut HashSet<&'a str>, tops: &mut Vec<&'a str>) {
        for o in objs {
            let hit = inside || sel(o);
            if hit {
                removed.insert(&o.common.id);
                if !inside {
                    tops.push(&o.common.id);
                }
            }
            mark(&o.children, hit, sel, removed, tops);
        }
    }
    mark(&d.children, false, &select_object, &mut removed, &mut tops);

    // Connections, with their owner (= source object).
    let mut connections: Vec<(&Connection, &str)> = Vec::new();
    walk_objects(&d.children, &mut |o| connections.extend(o.source_connections.iter().map(|c| (c, o.common.id.as_str()))));

    let mut dead: HashSet<&str> = HashSet::new();
    loop {
        let before = dead.len();
        for (c, _) in &connections {
            if select_connection(c)
                || removed.contains(c.source.as_str())
                || removed.contains(c.target.as_str())
                || dead.contains(c.source.as_str())
                || dead.contains(c.target.as_str())
            {
                dead.insert(&c.common.id);
            }
        }
        if dead.len() == before {
            break;
        }
    }

    // Every dead connection gets its own op, also one that would go with its owner: removing it
    // takes its id out of its target's `targetConnections` (found by the model diff, 49).
    let mut ops: Vec<Op> =
        connections.iter().filter(|(c, _)| dead.contains(c.common.id.as_str())).map(|(c, _)| Op::RemoveConnection { id: c.common.id.clone() }).collect();
    ops.extend(tops.into_iter().map(|id| Op::RemoveObject { id: id.to_string() }));
    ops
}
