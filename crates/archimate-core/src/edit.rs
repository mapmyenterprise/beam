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

use std::collections::HashSet;

use serde::Serialize;

use crate::arm;
use crate::catalog::{self, FOLDER_RELATIONS};
use crate::model::*;
use crate::rules::{Rules, Violation};

mod clipboard;
mod reconnect;
pub use clipboard::Clip;
mod structure;
mod layout;
pub use layout::{default_figure_size, Align, Match, Order};

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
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
}

/// Primitive, invertible model change.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Insert into a folder (`index: None` = append).
    InsertItem { folder: String, index: Option<usize>, item: Item },
    RemoveItem { id: String },
    /// Insert into a diagram or into a diagram object (nesting).
    InsertObject { parent: String, index: Option<usize>, object: DiagramObject },
    RemoveObject { id: String },
    /// Move a diagram object (with its subtree and connections) into another parent (reparent).
    MoveObject { id: String, parent: String, index: Option<usize> },
    /// Insert into the `sourceConnections` of a diagram object; the id also goes into the
    /// target's `targetConnections` (`target_index: None` = append, like Archi's `connect`).
    InsertConnection { owner: String, index: Option<usize>, target_index: Option<usize>, connection: Connection },
    RemoveConnection { id: String },
    SetBounds { id: String, bounds: Option<Bounds> },
    SetName { id: String, name: Option<String> },
    SetDocumentation { id: String, documentation: Option<String> },
    /// Replace the whole user property list (Archi's property commands each change one entry;
    /// the resulting list is the same).
    SetProperties { id: String, properties: Vec<Property> },
    /// The model's `purpose` (Archi: Model "Purpose" field).
    SetPurpose { purpose: Option<String> },
    /// A view's viewpoint id (`None` = no viewpoint).
    SetViewpoint { id: String, viewpoint: Option<String> },
    /// A note's text (`content` child element).
    SetContent { id: String, content: Option<String> },
    SetBendpoints { id: String, bendpoints: Vec<Bendpoint> },
    /// Set (or with `None` remove) a stored attribute kept in `extra_attrs`, e.g. `fillColor`.
    SetAttr { id: String, key: String, value: Option<String> },
    /// A feature (`<feature name=… value=…/>`, e.g. `labelExpression`); `None` removes it.
    SetFeature { id: String, name: String, value: Option<String> },
    /// Replace the whole model (imports and merges: one undo step, like Archi's "Import Model").
    ReplaceModel { model: Box<Model> },
    /// Insert a sub-folder into a folder (`index: None` = append).
    InsertFolder { parent: String, index: Option<usize>, folder: Folder },
    /// Add a profile (specialization) to the model's list (`index: None` = after the last one).
    InsertProfile { index: Option<usize>, profile: crate::xml::Node },
    RemoveProfile { id: String },
    /// Change a relationship's source and target concepts.
    SetEnds { id: String, source: String, target: String },
    /// Move one end of a connection to another diagram object (`index`: position in the new
    /// object's source/target list, `None` = append, as Archi's `connect`).
    MoveConnectionEnd { id: String, source_end: bool, object: String, index: Option<usize> },
    RemoveFolder { id: String },
}

// ───────────────────────── model navigation (mutable) ─────────────────────────

fn item_id(item: &Item) -> Option<&str> {
    match item {
        Item::Element(e) => Some(&e.common.id),
        Item::Relationship(r) => Some(&r.common.id),
        Item::Diagram(d) => Some(&d.common.id),
        Item::Other(n) => n.attr("id"),
    }
}

fn folders_mut<'a>(folders: &'a mut [Folder], f: &mut dyn FnMut(&mut Folder) -> bool) -> bool {
    for folder in folders {
        if f(folder) || folders_mut(&mut folder.folders, f) {
            return true;
        }
    }
    false
}

fn diagrams_mut(model: &mut Model, f: &mut dyn FnMut(&mut Diagram) -> bool) -> bool {
    folders_mut(&mut model.folders, &mut |folder| {
        folder.items.iter_mut().any(|i| match i {
            Item::Diagram(d) => f(d),
            _ => false,
        })
    })
}

/// Visit every child list in a subtree; `f(parent_id, children)` returns true to stop.
fn child_lists_mut(
    parent: &str,
    children: &mut Vec<DiagramObject>,
    f: &mut dyn FnMut(&str, &mut Vec<DiagramObject>) -> bool,
) -> bool {
    if f(parent, children) {
        return true;
    }
    for c in children.iter_mut() {
        let id = c.common.id.clone();
        if child_lists_mut(&id, &mut c.children, f) {
            return true;
        }
    }
    false
}

fn all_child_lists_mut(model: &mut Model, f: &mut dyn FnMut(&str, &mut Vec<DiagramObject>) -> bool) -> bool {
    diagrams_mut(model, &mut |d| {
        let id = d.common.id.clone();
        child_lists_mut(&id, &mut d.children, f)
    })
}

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
fn connection_owner(model: &Model, id: &str) -> Option<String> {
    if crate::arm::find_object(model, id).is_some() {
        return Some(id.to_string());
    }
    let mut owner = None;
    for d in model.diagrams() {
        walk_objects(&d.children, &mut |o| {
            if owner.is_none() && o.source_connections.iter().any(|c| c.common.id == id) {
                owner = Some(o.common.id.clone());
            }
        });
    }
    owner
}

fn object_mut<'a>(model: &'a mut Model, id: &str) -> Option<&'a mut DiagramObject> {
    fn in_folders<'a>(folders: &'a mut [Folder], id: &str) -> Option<&'a mut DiagramObject> {
        for f in folders.iter_mut() {
            for item in f.items.iter_mut() {
                if let Item::Diagram(d) = item {
                    if let Some(o) = find_object_mut(&mut d.children, id) {
                        return Some(o);
                    }
                }
            }
            if let Some(o) = in_folders(&mut f.folders, id) {
                return Some(o);
            }
        }
        None
    }
    in_folders(&mut model.folders, id)
}

/// `targetConnections` list of a diagram object or connection.
fn target_list_mut<'a>(model: &'a mut Model, id: &str) -> Option<&'a mut Vec<String>> {
    fn in_objects<'a>(list: &'a mut [DiagramObject], id: &str) -> Option<&'a mut Vec<String>> {
        for o in list.iter_mut() {
            if o.common.id == id {
                return Some(&mut o.target_connections);
            }
            if let Some(c) = o.source_connections.iter_mut().find(|c| c.common.id == id) {
                return Some(&mut c.target_connections);
            }
            if let Some(found) = in_objects(&mut o.children, id) {
                return Some(found);
            }
        }
        None
    }
    fn in_folders<'a>(folders: &'a mut [Folder], id: &str) -> Option<&'a mut Vec<String>> {
        for f in folders.iter_mut() {
            for item in f.items.iter_mut() {
                if let Item::Diagram(d) = item {
                    if let Some(found) = in_objects(&mut d.children, id) {
                        return Some(found);
                    }
                }
            }
            if let Some(found) = in_folders(&mut f.folders, id) {
                return Some(found);
            }
        }
        None
    }
    in_folders(&mut model.folders, id)
}

/// Shared fields (name, documentation, properties) of any object with an id: the model, a
/// folder, a concept, a view, a diagram object or a connection.
fn common_mut<'a>(model: &'a mut Model, id: &str) -> Option<&'a mut Common> {
    fn in_objects<'a>(list: &'a mut [DiagramObject], id: &str) -> Option<&'a mut Common> {
        for o in list.iter_mut() {
            if o.common.id == id {
                return Some(&mut o.common);
            }
            if let Some(c) = o.source_connections.iter_mut().find(|c| c.common.id == id) {
                return Some(&mut c.common);
            }
            if let Some(found) = in_objects(&mut o.children, id) {
                return Some(found);
            }
        }
        None
    }
    fn in_objects_ref(list: &[DiagramObject], id: &str) -> bool {
        list.iter().any(|o| o.common.id == id || o.source_connections.iter().any(|c| c.common.id == id) || in_objects_ref(&o.children, id))
    }
    fn in_folders<'a>(folders: &'a mut [Folder], id: &str) -> Option<&'a mut Common> {
        for f in folders.iter_mut() {
            if f.common.id == id {
                return Some(&mut f.common);
            }
            // Find the item first, then borrow it mutably (a conditional return of a borrow
            // inside the loop does not pass the borrow checker).
            let holds = |i: &Item| match i {
                Item::Element(e) => e.common.id == id,
                Item::Relationship(r) => r.common.id == id,
                Item::Diagram(d) => d.common.id == id || in_objects_ref(&d.children, id),
                Item::Other(_) => false,
            };
            if let Some(at) = f.items.iter().position(holds) {
                return match &mut f.items[at] {
                    Item::Element(e) => Some(&mut e.common),
                    Item::Relationship(r) => Some(&mut r.common),
                    Item::Diagram(d) => {
                        if d.common.id == id { Some(&mut d.common) } else { in_objects(&mut d.children, id) }
                    }
                    Item::Other(_) => None,
                };
            }
            if let Some(found) = in_folders(&mut f.folders, id) {
                return Some(found);
            }
        }
        None
    }
    if model.common.id == id {
        return Some(&mut model.common);
    }
    in_folders(&mut model.folders, id)
}

/// EMF does not serialize a String feature equal to its default `""` (metamodel.md §1), so an
/// empty value is stored as "unset".
fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn take_object(model: &mut Model, id: &str) -> Option<(String, usize, DiagramObject)> {
    let mut taken = None;
    all_child_lists_mut(model, &mut |pid, list| match list.iter().position(|o| o.common.id == id) {
        Some(at) => {
            taken = Some((pid.to_string(), at, list.remove(at)));
            true
        }
        None => false,
    });
    taken
}

fn put_object(model: &mut Model, parent: &str, index: Option<usize>, object: DiagramObject) -> Result<(), DiagramObject> {
    let mut slot = Some(object);
    all_child_lists_mut(model, &mut |pid, list| {
        if pid != parent {
            return false;
        }
        let at = index.unwrap_or(list.len()).min(list.len());
        list.insert(at, slot.take().unwrap());
        true
    });
    slot.map_or(Ok(()), Err)
}

fn apply(model: &mut Model, op: Op) -> Result<Op, EditError> {
    match op {
        Op::InsertItem { folder, index, item } => {
            let id = item_id(&item).unwrap_or_default().to_string();
            let mut slot = Some(item);
            let ok = folders_mut(&mut model.folders, &mut |f| {
                if f.common.id != folder {
                    return false;
                }
                let at = index.unwrap_or(f.items.len()).min(f.items.len());
                f.items.insert(at, slot.take().unwrap());
                true
            });
            ok.then_some(Op::RemoveItem { id }).ok_or(EditError::NotFound { id: folder })
        }
        Op::RemoveItem { id } => {
            let mut inverse = None;
            folders_mut(&mut model.folders, &mut |f| match f.items.iter().position(|i| item_id(i) == Some(&id)) {
                Some(at) => {
                    let item = f.items.remove(at);
                    inverse = Some(Op::InsertItem { folder: f.common.id.clone(), index: Some(at), item });
                    true
                }
                None => false,
            });
            inverse.ok_or(EditError::NotFound { id })
        }
        Op::InsertObject { parent, index, object } => {
            let id = object.common.id.clone();
            put_object(model, &parent, index, object).map_err(|_| EditError::NotFound { id: parent })?;
            Ok(Op::RemoveObject { id })
        }
        Op::RemoveObject { id } => {
            let (parent, at, object) = take_object(model, &id).ok_or(EditError::NotFound { id })?;
            Ok(Op::InsertObject { parent, index: Some(at), object })
        }
        Op::MoveObject { id, parent, index } => {
            let (old_parent, old_index, object) = take_object(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            // Fails if `parent` is gone or inside the moved subtree; then put the object back.
            if let Err(object) = put_object(model, &parent, index, object) {
                put_object(model, &old_parent, Some(old_index), object).expect("old parent still exists");
                return Err(EditError::NotFound { id: parent });
            }
            Ok(Op::MoveObject { id, parent: old_parent, index: Some(old_index) })
        }
        Op::InsertConnection { owner, index, target_index, connection } => {
            let (id, target) = (connection.common.id.clone(), connection.target.clone());
            let o = object_mut(model, &owner).ok_or(EditError::NotFound { id: owner })?;
            let at = index.unwrap_or(o.source_connections.len()).min(o.source_connections.len());
            o.source_connections.insert(at, connection);
            // A dangling target has no list; the writer only lists connections that exist anyway.
            if let Some(list) = target_list_mut(model, &target) {
                if !list.contains(&id) {
                    list.insert(target_index.unwrap_or(list.len()).min(list.len()), id.clone());
                }
            }
            Ok(Op::RemoveConnection { id })
        }
        Op::RemoveConnection { id } => {
            let mut removed = None;
            all_child_lists_mut(model, &mut |_, list| {
                for o in list.iter_mut() {
                    if let Some(at) = o.source_connections.iter().position(|c| c.common.id == id) {
                        removed = Some((o.common.id.clone(), at, o.source_connections.remove(at)));
                        return true;
                    }
                }
                false
            });
            let (owner, index, connection) = removed.ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let target_index = target_list_mut(model, &connection.target).and_then(|list| {
                let at = list.iter().position(|c| *c == id)?;
                list.remove(at);
                Some(at)
            });
            Ok(Op::InsertConnection { owner, index: Some(index), target_index, connection })
        }
        Op::SetBounds { id, bounds } => {
            let o = object_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let old = std::mem::replace(&mut o.bounds, bounds);
            Ok(Op::SetBounds { id, bounds: old })
        }
        Op::SetName { id, name } => {
            let c = common_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let old = std::mem::replace(&mut c.name, name);
            Ok(Op::SetName { id, name: old })
        }
        Op::SetDocumentation { id, documentation } => {
            let c = common_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let old = std::mem::replace(&mut c.documentation, documentation);
            Ok(Op::SetDocumentation { id, documentation: old })
        }
        Op::SetProperties { id, properties } => {
            let c = common_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let old = std::mem::replace(&mut c.properties, properties);
            Ok(Op::SetProperties { id, properties: old })
        }
        Op::SetViewpoint { id, viewpoint } => {
            let mut old = None;
            let found = diagrams_mut(model, &mut |d| {
                if d.common.id == id {
                    old = std::mem::replace(&mut d.viewpoint, viewpoint.clone());
                    true
                } else {
                    false
                }
            });
            if !found {
                return Err(EditError::NotFound { id });
            }
            Ok(Op::SetViewpoint { id, viewpoint: old })
        }
        Op::SetContent { id, content } => {
            let c = common_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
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
            Ok(Op::SetContent { id, content: old })
        }
        Op::SetPurpose { purpose } => {
            let old = std::mem::replace(&mut model.purpose, purpose);
            Ok(Op::SetPurpose { purpose: old })
        }
        Op::SetBendpoints { id, bendpoints } => {
            let mut old = None;
            all_child_lists_mut(model, &mut |_, list| {
                for o in list.iter_mut() {
                    if let Some(c) = o.source_connections.iter_mut().find(|c| c.common.id == id) {
                        old = Some(std::mem::replace(&mut c.bendpoints, bendpoints.clone()));
                        return true;
                    }
                }
                false
            });
            let old = old.ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            Ok(Op::SetBendpoints { id, bendpoints: old })
        }
        Op::InsertProfile { index, profile } => {
            let id = profile.attr("id").unwrap_or("").to_string();
            let children = &mut model.common.extra_children;
            let after_last = children.iter().rposition(|n| n.name == "profile").map_or(children.len(), |i| i + 1);
            children.insert(index.unwrap_or(after_last).min(children.len()), profile);
            Ok(Op::RemoveProfile { id })
        }
        Op::RemoveProfile { id } => {
            let children = &mut model.common.extra_children;
            let at = children.iter().position(|n| n.name == "profile" && n.attr("id") == Some(id.as_str())).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let profile = children.remove(at);
            Ok(Op::InsertProfile { index: Some(at), profile })
        }
        Op::SetEnds { id, source, target } => {
            let mut old = None;
            folders_mut(&mut model.folders, &mut |f| {
                for item in f.items.iter_mut() {
                    if let Item::Relationship(r) = item {
                        if r.common.id == id {
                            old = Some((std::mem::replace(&mut r.source, source.clone()), std::mem::replace(&mut r.target, target.clone())));
                            return true;
                        }
                    }
                }
                false
            });
            let (source, target) = old.ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            Ok(Op::SetEnds { id, source, target })
        }
        Op::MoveConnectionEnd { id, source_end, object, index } => {
            if source_end {
                // The new source is a figure or a connection; either way the connection goes into the
                // list of the figure that owns it (connections from connections are kept flat, see io.rs).
                let new_owner = connection_owner(model, &object).ok_or_else(|| EditError::NotFound { id: object.clone() })?;
                // Take the connection, and the connections starting on it, out of its owner's list.
                let mut taken = None;
                all_child_lists_mut(model, &mut |_, list| {
                    for o in list.iter_mut() {
                        if let Some(at) = o.source_connections.iter().position(|c| c.common.id == id) {
                            let mut subtree: HashSet<String> = HashSet::from([id.clone()]);
                            while let Some(c) = o.source_connections.iter().find(|c| !subtree.contains(&c.common.id) && subtree.contains(&c.source)) {
                                subtree.insert(c.common.id.clone());
                            }
                            let main = o.source_connections.remove(at);
                            let (nested, rest): (Vec<Connection>, Vec<Connection>) =
                                std::mem::take(&mut o.source_connections).into_iter().partition(|c| subtree.contains(&c.common.id));
                            o.source_connections = rest;
                            taken = Some((o.common.id.clone(), at, main, nested));
                            return true;
                        }
                    }
                    false
                });
                let (_, old_at, mut c, nested) = taken.ok_or_else(|| EditError::NotFound { id: id.clone() })?;
                let old_source = std::mem::replace(&mut c.source, object.clone());
                let o = object_mut(model, &new_owner).ok_or_else(|| EditError::NotFound { id: new_owner.clone() })?;
                let at = index.unwrap_or(o.source_connections.len()).min(o.source_connections.len());
                o.source_connections.splice(at..at, std::iter::once(c).chain(nested));
                Ok(Op::MoveConnectionEnd { id, source_end, object: old_source, index: Some(old_at) })
            } else {
                let mut old = None;
                all_child_lists_mut(model, &mut |_, list| {
                    for o in list.iter_mut() {
                        if let Some(c) = o.source_connections.iter_mut().find(|c| c.common.id == id) {
                            old = Some(std::mem::replace(&mut c.target, object.clone()));
                            return true;
                        }
                    }
                    false
                });
                let old = old.ok_or_else(|| EditError::NotFound { id: id.clone() })?;
                let old_at = target_list_mut(model, &old).and_then(|l| {
                    let at = l.iter().position(|t| *t == id)?;
                    l.remove(at);
                    Some(at)
                });
                let list = target_list_mut(model, &object).ok_or_else(|| EditError::NotFound { id: object.clone() })?;
                let at = index.unwrap_or(list.len()).min(list.len());
                list.insert(at, id.clone());
                Ok(Op::MoveConnectionEnd { id, source_end, object: old, index: old_at })
            }
        }
        Op::InsertFolder { parent, index, folder } => {
            let id = folder.common.id.clone();
            let mut slot = Some(folder);
            let ok = folders_mut(&mut model.folders, &mut |f| {
                if f.common.id != parent {
                    return false;
                }
                let at = index.unwrap_or(f.folders.len()).min(f.folders.len());
                f.folders.insert(at, slot.take().unwrap());
                true
            });
            ok.then_some(Op::RemoveFolder { id }).ok_or(EditError::NotFound { id: parent })
        }
        Op::RemoveFolder { id } => {
            let mut inverse = None;
            folders_mut(&mut model.folders, &mut |f| match f.folders.iter().position(|s| s.common.id == id) {
                Some(at) => {
                    let folder = f.folders.remove(at);
                    inverse = Some(Op::InsertFolder { parent: f.common.id.clone(), index: Some(at), folder });
                    true
                }
                None => false,
            });
            inverse.ok_or(EditError::NotFound { id })
        }
        Op::ReplaceModel { model: new } => {
            let old = std::mem::replace(model, *new);
            Ok(Op::ReplaceModel { model: Box::new(old) })
        }
        Op::SetFeature { id, name, value } => {
            let c = common_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let at = c.extra_children.iter().position(|n| n.name == "feature" && n.attr("name") == Some(name.as_str()));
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
                    n.attrs = vec![("name".into(), name.clone()), ("value".into(), v)];
                    let pos = c.extra_children.iter().rposition(|n| n.name == "feature").map_or(0, |i| i + 1);
                    c.extra_children.insert(pos, n);
                }
                (None, None) => {}
            }
            Ok(Op::SetFeature { id, name, value: old })
        }
        Op::SetAttr { id, key, value } => {
            let c = common_mut(model, &id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let at = c.extra_attrs.iter().position(|(k, _)| *k == key);
            let old = match (at, value) {
                (Some(i), Some(v)) => Some(std::mem::replace(&mut c.extra_attrs[i].1, v)),
                (Some(i), None) => Some(c.extra_attrs.remove(i).1),
                (None, Some(v)) => {
                    c.extra_attrs.push((key.clone(), v));
                    None
                }
                (None, None) => None,
            };
            Ok(Op::SetAttr { id, key, value: old })
        }
    }
}

/// Apply ops in order; on failure undo the ones already applied. Returns the inverses in apply order.
fn run(model: &mut Model, ops: Vec<Op>) -> Result<Vec<Op>, EditError> {
    let mut inverses = Vec::with_capacity(ops.len());
    for op in ops {
        match apply(model, op) {
            Ok(inv) => inverses.push(inv),
            Err(e) => {
                for inv in inverses.into_iter().rev() {
                    apply(model, inv).expect("rollback of a just-applied op cannot fail");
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
        images: Default::default(),
        folders: FOLDERS
            .iter()
            .map(|(name, kind)| Folder {
                common: Common { id: ids.next_id(), name: Some(name.to_string()), ..Default::default() },
                kind: Some(kind.to_string()),
                ..Default::default()
            })
            .collect(),
    }
}

// ───────────────────────── editor ─────────────────────────

#[derive(Debug, Clone)]
struct Transaction {
    label: String,
    /// Ops to apply, in reverse order, to step back (undo stack) or forward again (redo stack).
    ops: Vec<Op>,
}

/// Result of a command that created things.
#[derive(Debug, Clone, Serialize)]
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
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    /// `undo.len()` at the last save (`CommandStack.markSaveLocation`); `None` = unreachable.
    save_point: Option<usize>,
    ids: IdGen,
}

impl Editor {
    pub fn new(model: Model, seed: u64) -> Self {
        Editor { model, undo: Vec::new(), redo: Vec::new(), save_point: Some(0), ids: IdGen::new(seed) }
    }

    pub fn model(&self) -> &Model {
        &self.model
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
        then: impl FnOnce(&Model, &mut IdGen) -> Result<Vec<Op>, EditError>,
    ) -> Result<(), EditError> {
        if first.is_empty() {
            return Err(EditError::Empty);
        }
        let mut inverses = run(&mut self.model, first)?;
        match then(&self.model, &mut self.ids).and_then(|ops| run(&mut self.model, ops)) {
            Ok(more) => inverses.extend(more),
            Err(e) => {
                for inv in inverses.into_iter().rev() {
                    apply(&mut self.model, inv).expect("rollback of a just-applied op cannot fail");
                }
                return Err(e);
            }
        }
        self.undo.push(Transaction { label: label.to_string(), ops: inverses });
        // A save point in the discarded redo branch can never be reached again.
        if self.save_point.is_some_and(|p| p >= self.undo.len()) {
            self.save_point = None;
        }
        self.redo.clear();
        Ok(())
    }

    pub fn undo(&mut self) -> Option<String> {
        let tx = self.undo.pop()?;
        let ops = run(&mut self.model, tx.ops.into_iter().rev().collect()).expect("undo of a committed transaction");
        self.redo.push(Transaction { label: tx.label.clone(), ops });
        Some(tx.label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let tx = self.redo.pop()?;
        let ops = run(&mut self.model, tx.ops.into_iter().rev().collect()).expect("redo of an undone transaction");
        self.undo.push(Transaction { label: tx.label.clone(), ops });
        Some(tx.label)
    }

    fn top_folder(&self, kind: &str) -> Result<String, EditError> {
        top_folder(&self.model, kind)
    }

    /// Diagram id of a container (view or diagram object) that Archi lets you drop into: the view,
    /// a Group, or an ArchiMate element figure other than a Junction.
    fn container_view(&self, parent: &str) -> Result<String, EditError> {
        if self.model.diagrams().any(|d| d.common.id == parent) {
            return Ok(parent.to_string());
        }
        let invalid = || EditError::InvalidParent { id: parent.to_string() };
        let (d, o) = arm::find_object(&self.model, parent).ok_or_else(invalid)?;
        let ok = match o.kind.as_str() {
            "Group" => true,
            "DiagramObject" => o.archimate_element.as_deref().and_then(|e| self.model.element(e)).is_some_and(|e| e.kind != "Junction"),
            _ => false,
        };
        if ok { Ok(d.common.id.clone()) } else { Err(invalid()) }
    }

    fn diagram(&self, id: &str) -> Result<&Diagram, EditError> {
        self.model.diagrams().find(|d| d.common.id == id).ok_or_else(|| EditError::NotFound { id: id.to_string() })
    }

    fn new_object(&mut self, element_id: &str, kind: &str, x: i32, y: i32, size: Option<(i32, i32)>) -> DiagramObject {
        let (w, h) = size.unwrap_or_else(|| catalog::default_size(kind));
        DiagramObject {
            common: Common { id: self.ids.next_id(), ..Default::default() },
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
    pub fn create_element(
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
            common: Common {
                id: self.ids.next_id(),
                name: (!name.is_empty() || kind != "Junction").then(|| name.to_string()),
                ..Default::default()
            },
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
                Op::InsertItem { folder, index: None, item: Item::Element(element) },
                Op::InsertObject { parent: parent.to_string(), index: None, object },
            ],
            |model, ids| arm_ops(model, ids, parent, &child, &chosen, &mut Vec::new()),
        )?;
        Ok(created)
    }

    /// Put an existing element on a view (drag from the model tree). Nested into an element, ARM
    /// applies as in [`Editor::create_element`].
    pub fn add_to_view(
        &mut self,
        parent: &str,
        element_id: &str,
        x: i32,
        y: i32,
        relation: Option<&str>,
    ) -> Result<Created, EditError> {
        let kind = self
            .model
            .element(element_id)
            .map(|e| e.kind.clone())
            .ok_or_else(|| EditError::NotFound { id: element_id.to_string() })?;
        self.container_view(parent)?;
        let object = self.new_object(element_id, &kind, x, y, None);
        let created = Created { concept: None, diagram: object.common.id.clone() };
        let child = vec![created.diagram.clone()];
        let chosen: Vec<(String, String)> = relation.map(|k| (created.diagram.clone(), k.to_string())).into_iter().collect();
        self.commit_staged(
            "Add to View",
            vec![Op::InsertObject { parent: parent.to_string(), index: None, object }],
            |model, ids| arm_ops(model, ids, parent, &child, &chosen, &mut Vec::new()),
        )?;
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
    pub fn nest(
        &mut self,
        parent: &str,
        moves: &[(String, i32, i32)],
        relations: &[(String, String)],
    ) -> Result<Vec<Created>, EditError> {
        let view = self.container_view(parent)?;
        let into_object = view != parent;
        let mut first = Vec::new();
        let mut reparented = Vec::new();
        for (id, x, y) in moves {
            let (d, o) = arm::find_object(&self.model, id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            if d.common.id != view || id == parent || subtree_contains(o, parent) {
                return Err(EditError::InvalidParent { id: parent.to_string() });
            }
            let b = o.bounds.unwrap_or_default();
            let (x, y) = if into_object { ((*x).max(0), (*y).max(0)) } else { (*x, *y) };
            if parent_of(d, id).as_deref() != Some(parent) {
                first.push(Op::MoveObject { id: id.clone(), parent: parent.to_string(), index: None });
                reparented.push(id.clone());
            }
            first.push(Op::SetBounds { id: id.clone(), bounds: Some(Bounds { x, y, ..b }) });
        }
        let mut created = Vec::new();
        self.commit_staged("Move", first, |model, ids| arm_ops(model, ids, parent, &reparented, relations, &mut created))?;
        Ok(created)
    }

    /// For the nesting dialog: per element to be nested into `parent` (a diagram object), the
    /// relationship types ARM offers, parent -> child, in Archi's order. Pairs with nothing to offer are left out.
    pub fn nesting_options(&self, parent: &str, child_elements: &[String]) -> Vec<(String, Vec<&'static str>)> {
        let Some(pe) = arm::find_object(&self.model, parent).and_then(|(_, o)| o.archimate_element.clone()) else {
            return Vec::new();
        };
        child_elements
            .iter()
            .map(|ce| (ce.clone(), arm::offered_kinds(&self.model, &pe, ce)))
            .filter(|(_, kinds)| !kinds.is_empty())
            .collect()
    }

    /// As [`Editor::nesting_options`] for a new element of type `kind` (palette create).
    pub fn nesting_options_for_new(&self, parent: &str, kind: &str) -> Vec<&'static str> {
        match arm::find_object(&self.model, parent).and_then(|(_, o)| o.archimate_element.clone()) {
            Some(pe) => arm::offered_kinds_for_new(&self.model, &pe, kind),
            None => Vec::new(),
        }
    }

    /// New relationship + connection between two diagram objects of `view`, validated with Archi's
    /// rules (the connection-policy check). Either end may be a relationship's connection (a
    /// relationship to or from a relationship, e.g. an association to an access); a connection that
    /// starts on a connection is kept in the list of the figure owning that connection.
    pub fn create_connection(
        &mut self,
        view: &str,
        source_object: &str,
        target_object: &str,
        kind: &str,
    ) -> Result<Created, EditError> {
        let d = self.diagram(view)?;
        let element_of = |id: &str| -> Result<String, EditError> {
            let mut found = None;
            walk_objects(&d.children, &mut |o| {
                if o.common.id == id {
                    found = o.archimate_element.clone();
                }
            });
            found.ok_or_else(|| EditError::NotFound { id: id.to_string() })
        };
        let relationship_of = |id: &str| -> Option<String> {
            arm::find_connection(&self.model, id).filter(|(cd, _)| cd.common.id == view).and_then(|(_, c)| c.archimate_relationship.clone())
        };
        let source = element_of(source_object).or_else(|e| relationship_of(source_object).ok_or(e))?;
        let target = element_of(target_object).or_else(|e| relationship_of(target_object).ok_or(e))?;
        let owner = connection_owner(&self.model, source_object).ok_or_else(|| EditError::NotFound { id: source_object.to_string() })?;
        Rules::new(&self.model).check(&source, &target, kind).map_err(|violation| EditError::NotAllowed { violation })?;

        let folder = self.top_folder(FOLDER_RELATIONS)?;
        let relationship = Relationship {
            common: Common { id: self.ids.next_id(), ..Default::default() },
            kind: kind.to_string(),
            source,
            target,
        };
        let connection = arm::new_connection(&mut self.ids, source_object, target_object, &relationship.common.id);
        let created = Created { concept: Some(relationship.common.id.clone()), diagram: connection.common.id.clone() };
        self.commit(
            &format!("New {}", spaced(kind.trim_end_matches("Relationship"))),
            vec![
                Op::InsertItem { folder, index: None, item: Item::Relationship(relationship) },
                Op::InsertConnection { owner, index: None, target_index: None, connection },
            ],
        )?;
        Ok(created)
    }

    /// Move and/or resize diagram objects in one undo step. Bounds are relative to the parent.
    pub fn set_bounds(&mut self, changes: &[(String, Bounds)]) -> Result<(), EditError> {
        let label = if changes.iter().all(|(id, b)| {
            self.current_bounds(id).is_some_and(|old| old.width == b.width && old.height == b.height)
        }) {
            "Move"
        } else {
            "Resize"
        };
        let ops = changes.iter().map(|(id, b)| Op::SetBounds { id: id.clone(), bounds: Some(*b) }).collect();
        self.commit(label, ops)
    }

    fn current_bounds(&self, id: &str) -> Option<Bounds> {
        let mut found = None;
        for d in self.model.diagrams() {
            walk_objects(&d.children, &mut |o| {
                if o.common.id == id {
                    found = o.bounds;
                }
            });
        }
        found
    }

    /// Rename any object with an id (model, folder, concept, view, diagram object, connection).
    /// An empty name is unset, as EMF writes it.
    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), EditError> {
        // `RenameCommandHandler.canRename`: top-level folders keep their names.
        if self.model.folders.iter().any(|f| f.common.id == id) {
            return Err(EditError::NotRenamable { id: id.to_string() });
        }
        self.commit("Rename", vec![Op::SetName { id: id.to_string(), name: non_empty(name) }])
    }

    /// Set a view's viewpoint (`""` = none). Archi's label: "Set Viewpoint" (ViewpointSection).
    pub fn set_viewpoint(&mut self, view: &str, viewpoint: &str) -> Result<(), EditError> {
        self.diagram(view)?;
        self.commit("Viewpoint", vec![Op::SetViewpoint { id: view.to_string(), viewpoint: non_empty(viewpoint) }])
    }

    pub fn set_documentation(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        self.commit("Documentation", vec![Op::SetDocumentation { id: id.to_string(), documentation: non_empty(text) }])
    }

    pub fn set_purpose(&mut self, text: &str) -> Result<(), EditError> {
        self.commit("Purpose", vec![Op::SetPurpose { purpose: non_empty(text) }])
    }

    pub fn properties(&self, id: &str) -> Result<Vec<Property>, EditError> {
        crate::query::common(&self.model, id).map(|c| c.properties.clone()).ok_or_else(|| EditError::NotFound { id: id.to_string() })
    }

    fn change_properties(&mut self, id: &str, label: &str, f: impl FnOnce(&mut Vec<Property>) -> bool) -> Result<(), EditError> {
        let mut props = self.properties(id)?;
        if !f(&mut props) {
            return Err(EditError::Empty);
        }
        self.commit(label, vec![Op::SetProperties { id: id.to_string(), properties: props }])
    }

    /// Archi's `NewPropertyCommand`: insert at `index` (`None` or out of range = append).
    pub fn add_property(&mut self, id: &str, index: Option<usize>, key: &str, value: &str) -> Result<(), EditError> {
        self.change_properties(id, "New Property", |p| {
            let at = index.filter(|i| *i <= p.len()).unwrap_or(p.len());
            p.insert(at, Property { key: non_empty(key), value: non_empty(value) });
            true
        })
    }

    /// Archi's `RemovePropertyCommand`s for the given positions.
    pub fn remove_properties(&mut self, id: &str, indices: &[usize]) -> Result<(), EditError> {
        self.change_properties(id, "Remove Property", |p| {
            let before = p.len();
            let mut i = 0;
            p.retain(|_| {
                i += 1;
                !indices.contains(&(i - 1))
            });
            p.len() != before
        })
    }

    pub fn set_property_key(&mut self, id: &str, index: usize, key: &str) -> Result<(), EditError> {
        self.change_properties(id, "Set Property Name", |p| match p.get_mut(index) {
            Some(prop) if prop.key != non_empty(key) => {
                prop.key = non_empty(key);
                true
            }
            _ => false,
        })
    }

    pub fn set_property_value(&mut self, id: &str, index: usize, value: &str) -> Result<(), EditError> {
        self.change_properties(id, "Set Property Value", |p| match p.get_mut(index) {
            Some(prop) if prop.value != non_empty(value) => {
                prop.value = non_empty(value);
                true
            }
            _ => false,
        })
    }

    /// Archi's `MovePropertyCommand`.
    pub fn move_property(&mut self, id: &str, from: usize, to: usize) -> Result<(), EditError> {
        self.change_properties(id, "Move Property", |p| {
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
    fn bendpoint_frame(&self, connection: &str) -> Result<(Connection, (i32, i32), (i32, i32)), EditError> {
        let not_found = || EditError::NotFound { id: connection.to_string() };
        for d in self.model.diagrams() {
            let mut found = None;
            walk_objects(&d.children, &mut |o| {
                if let Some(c) = o.source_connections.iter().find(|c| c.common.id == connection) {
                    found = Some(c.clone());
                }
            });
            let Some(c) = found else { continue };
            // Connections ending on connections: not supported yet (as in view.rs).
            let s = absolute_bounds(d, &c.source).ok_or_else(not_found)?;
            let t = absolute_bounds(d, &c.target).ok_or_else(not_found)?;
            let centre = |b: Bounds| (b.x + b.width / 2, b.y + b.height / 2);
            return Ok((c, centre(s), centre(t)));
        }
        Err(not_found())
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
    pub fn create_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Create Bendpoint", |p, make| {
            let at = index.min(p.len());
            p.insert(at, make(x, y));
            true
        })
    }

    /// `MoveBendpointCommand`: bendpoint `index` to absolute view position `(x, y)`.
    pub fn move_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Move Bendpoint", |p, make| match p.get_mut(index) {
            Some(bp) => {
                *bp = make(x, y);
                true
            }
            None => false,
        })
    }

    /// `DeleteBendpointCommand`.
    pub fn delete_bendpoint(&mut self, connection: &str, index: usize) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Remove Bendpoint", |p, _| {
            if index >= p.len() {
                return false;
            }
            p.remove(index);
            true
        })
    }

    /// Straighten a connection (all bendpoints removed in one step).
    pub fn clear_bendpoints(&mut self, connection: &str) -> Result<(), EditError> {
        self.change_bendpoints(connection, "Remove Bendpoints", |p, _| {
            let had = !p.is_empty();
            p.clear();
            had
        })
    }

    /// Appearance of diagram objects/connections (Archi's Fill/Line/Font colour, alignment,
    /// position, figure type sections), one undo step. `None` = back to the default, which Archi
    /// does not write (the attribute is removed).
    /// Archi's "Import Model…": merge `imported` into this model, one undo step.
    pub fn import_model(
        &mut self,
        imported: &Model,
        opts: crate::importer::ImportOptions,
    ) -> Result<Vec<crate::importer::Status>, crate::importer::ImportError> {
        let (merged, status) = crate::importer::import_model(&self.model, imported, opts)?;
        self.replace_with("Import Model", merged);
        Ok(status)
    }

    /// Archi's CSV import into this model, one undo step.
    pub fn import_csv(&mut self, files: &crate::csv_import::CsvFiles) -> Result<Vec<crate::importer::Status>, crate::csv_import::CsvError> {
        let (merged, status) = crate::csv_import::import_csv(&self.model, files, &mut self.ids)?;
        self.replace_with("Import CSV", merged);
        Ok(status)
    }

    /// Replace the whole model as one undo step (imports, script runs); no step if nothing changed.
    /// Images are not part of the XML, so a model read from XML (a script's result) has none: it
    /// keeps the current model's images (backlog 44). Saving writes only the referenced ones.
    pub fn replace_with(&mut self, label: &str, mut model: Model) {
        for (path, bytes) in &self.model.images {
            model.images.entry(path.clone()).or_insert_with(|| bytes.clone());
        }
        if model != self.model {
            self.commit(label, vec![Op::ReplaceModel { model: Box::new(model) }]).expect("replacing the model cannot fail");
        }
    }

    pub fn set_appearance(&mut self, ids: &[String], key: &str, value: Option<&str>) -> Result<(), EditError> {
        let label = match key {
            "fillColor" => "Fill Colour",
            "lineColor" => "Line Colour",
            "fontColor" => "Font Colour",
            "textAlignment" => "Text Alignment",
            "textPosition" => "Text Position",
            "type" => "Figure",
            _ => return Err(EditError::UnknownType { kind: key.to_string() }),
        };
        let ops = ids.iter().map(|id| Op::SetAttr { id: id.clone(), key: key.to_string(), value: value.map(str::to_string) }).collect();
        self.commit(label, ops)
    }

    /// Delete diagram objects and/or connections from a view; the model is untouched.
    pub fn delete_from_view(&mut self, view: &str, ids: &[String]) -> Result<(), EditError> {
        let d = self.diagram(view)?;
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let ops = view_removal_ops(d, |o| selected.contains(o.common.id.as_str()), |c| selected.contains(c.common.id.as_str()));
        self.commit("Delete from View", ops)
    }

    /// Delete concepts from the model with Archi's cascade.
    pub fn delete_from_model(&mut self, ids: &[String]) -> Result<(), EditError> {
        let ops = self.model_deletion_ops(ids)?;
        self.commit("Delete", ops)
    }

    /// Ops for deleting concepts with Archi's cascade (relationships recursively, every view
    /// reference), without committing.
    fn model_deletion_ops(&self, ids: &[String]) -> Result<Vec<Op>, EditError> {
        let mut concepts: HashSet<String> = HashSet::new();
        for id in ids {
            if self.model.element(id).is_none() && !self.model.relationships().any(|r| &r.common.id == id) {
                return Err(EditError::NotFound { id: id.clone() });
            }
            concepts.insert(id.clone());
        }
        // Relationships of deleted concepts, recursively (relationships on relationships).
        loop {
            let before = concepts.len();
            for r in self.model.relationships() {
                if concepts.contains(&r.source) || concepts.contains(&r.target) {
                    concepts.insert(r.common.id.clone());
                }
            }
            if concepts.len() == before {
                break;
            }
        }

        let mut ops = Vec::new();
        for d in self.model.diagrams() {
            ops.extend(view_removal_ops(
                d,
                |o| o.archimate_element.as_ref().is_some_and(|e| concepts.contains(e)),
                |c| c.archimate_relationship.as_ref().is_some_and(|r| concepts.contains(r)),
            ));
        }
        // Relationships before elements, so undo re-inserts elements first.
        for r in self.model.relationships().filter(|r| concepts.contains(&r.common.id)) {
            ops.push(Op::RemoveItem { id: r.common.id.clone() });
        }
        for e in self.model.elements().filter(|e| concepts.contains(&e.common.id)) {
            ops.push(Op::RemoveItem { id: e.common.id.clone() });
        }
        Ok(ops)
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

fn subtree_contains(o: &DiagramObject, id: &str) -> bool {
    o.children.iter().any(|c| c.common.id == id || subtree_contains(c, id))
}

/// Id of the diagram object (or the diagram) that directly contains `id`.
fn parent_of(d: &Diagram, id: &str) -> Option<String> {
    fn find(parent: &str, list: &[DiagramObject], id: &str) -> Option<String> {
        list.iter().find_map(|o| if o.common.id == id { Some(parent.to_string()) } else { find(&o.common.id, &o.children, id) })
    }
    find(&d.common.id, &d.children, id)
}

/// ARM for `children` (diagram objects, already in `parent`), in Archi's order: the relationships
/// picked in the dialog (`chosen` = (child, type), each with its connection), then connections for
/// existing relationships. Nothing happens unless `parent` shows an ArchiMate element.
fn arm_ops(
    model: &Model,
    ids: &mut IdGen,
    parent: &str,
    children: &[String],
    chosen: &[(String, String)],
    created: &mut Vec<Created>,
) -> Result<Vec<Op>, EditError> {
    let element_of = |id: &str| arm::find_object(model, id).and_then(|(_, o)| o.archimate_element.clone());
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
            if !arm::offered_kinds(model, &pe, &ce).contains(&kind.as_str()) {
                return Err(EditError::NotOffered { kind: kind.clone() });
            }
            let relationship = Relationship {
                common: Common { id: ids.next_id(), ..Default::default() },
                kind: kind.clone(),
                source: pe.clone(),
                target: ce,
            };
            let connection = arm::new_connection(ids, parent, child, &relationship.common.id);
            created.push(Created { concept: Some(relationship.common.id.clone()), diagram: connection.common.id.clone() });
            ops.push(Op::InsertItem { folder: top_folder(model, FOLDER_RELATIONS)?, index: None, item: Item::Relationship(relationship) });
            ops.push(Op::InsertConnection { owner: parent.to_string(), index: None, target_index: None, connection });
        }
    }
    if let Some((child, _)) = chosen.iter().find(|(c, _)| !children.contains(c)) {
        return Err(EditError::NotFound { id: child.clone() });
    }
    ops.extend(arm::missing_connections(model, parent, children, ids));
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
fn view_removal_ops(
    d: &Diagram,
    select_object: impl Fn(&DiagramObject) -> bool,
    select_connection: impl Fn(&Connection) -> bool,
) -> Vec<Op> {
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

    // Connections owned by surviving objects need their own op; the rest go with their owner.
    let mut ops: Vec<Op> = connections
        .iter()
        .filter(|(c, owner)| dead.contains(c.common.id.as_str()) && !removed.contains(owner))
        .map(|(c, _)| Op::RemoveConnection { id: c.common.id.clone() })
        .collect();
    ops.extend(tops.into_iter().map(|id| Op::RemoveObject { id: id.to_string() }));
    ops
}
