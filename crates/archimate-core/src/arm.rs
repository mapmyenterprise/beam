//! Nested-element ARM ("automatic relationship management"), as Archi does it when an element is
//! nested into another one: `CreateNestedArchimateConnectionsWithDialogCommand`
//! (knowledge/archi-internals/commands-and-editing.md §4.5, diagram-model.md §8).
//!
//! Two parts, both from parent to child:
//! - [`offered_kinds`]: the relationship types the "Nested Elements Relationship" dialog offers, or
//!   nothing if the dialog would not open (`canAddNewRelationship`).
//! - [`missing_connections`]: connections Archi adds without asking, for existing relationships
//!   between parent and child that have no connection between the two objects yet
//!   (`createNewConnectionCommands`).
//!
//! Archi's default preferences are built in: new relation types = `NEW_RELATIONS_TYPES`, no
//! reverse types (`NEW_REVERSE_RELATIONS_TYPES` = 0), nested types = all 11 (`HIDDEN_RELATIONS_TYPES`).
//! Viewpoints never restrict relationship types (`viewpoints.xml` lists none), so the dialog's
//! viewpoint filter is a no-op.

use crate::edit::{IdGen, Op};
use crate::model::*;
use crate::rules::{self, Rules};

/// `NEW_RELATIONS_TYPES` default bits in `ConnectionPreferences.RELATION_KEYMAP` order: the dialog's list order.
pub const NEW_RELATION_KINDS: [&str; 6] = [
    "CompositionRelationship",
    "AggregationRelationship",
    "AccessRelationship",
    "AssignmentRelationship",
    "RealizationRelationship",
    "SpecializationRelationship",
];

const JUNCTION: &str = "Junction";

/// Relationship types the ARM dialog offers when `child_element` is nested into `parent_element`
/// (element ids), in dialog order. Empty = no dialog: the child is a Junction, a relationship of an
/// offered type already links parent to child (or a Specialization child to parent), or no type is valid.
pub fn offered_kinds(model: &Model, parent_element: &str, child_element: &str) -> Vec<&'static str> {
    match model.element(child_element) {
        Some(c) if c.kind != JUNCTION => {}
        _ => return Vec::new(),
    }
    if model.element(parent_element).is_none() {
        return Vec::new();
    }
    let blocked = model.relationships().any(|r| {
        (r.source == parent_element && r.target == child_element && NEW_RELATION_KINDS.contains(&r.kind.as_str()))
            // "Specialization is reversed normal direction"
            || (r.source == child_element && r.target == parent_element && r.kind == "SpecializationRelationship")
    });
    if blocked {
        return Vec::new();
    }
    let rules = Rules::new(model);
    NEW_RELATION_KINDS.into_iter().filter(|k| rules.check(parent_element, child_element, k).is_ok()).collect()
}

/// As [`offered_kinds`] for a child element that does not exist yet (palette create), by type.
pub fn offered_kinds_for_new(model: &Model, parent_element: &str, child_kind: &str) -> Vec<&'static str> {
    let Some(parent) = model.element(parent_element) else { return Vec::new() };
    if child_kind == JUNCTION {
        return Vec::new();
    }
    NEW_RELATION_KINDS.into_iter().filter(|k| rules::is_allowed(&parent.kind, child_kind, k)).collect()
}

/// A diagram object and the diagram it is on.
pub(crate) fn find_object<'a>(model: &'a Model, id: &str) -> Option<(&'a Diagram, &'a DiagramObject)> {
    fn find<'a>(list: &'a [DiagramObject], id: &str) -> Option<&'a DiagramObject> {
        list.iter().find_map(|o| if o.common.id == id { Some(o) } else { find(&o.children, id) })
    }
    model.diagrams().find_map(|d| find(&d.children, id).map(|o| (d, o)))
}

/// The view and connection with `id` (connections are connectable too: relationships to relationships).
pub(crate) fn find_connection<'a>(model: &'a Model, id: &str) -> Option<(&'a Diagram, &'a Connection)> {
    fn find<'a>(list: &'a [DiagramObject], id: &str) -> Option<&'a Connection> {
        list.iter().find_map(|o| o.source_connections.iter().find(|c| c.common.id == id).or_else(|| find(&o.children, id)))
    }
    model.diagrams().find_map(|d| find(&d.children, id).map(|c| (d, c)))
}

fn connections(objects: &[DiagramObject], out: &mut Vec<(String, Connection)>) {
    for o in objects {
        out.extend(o.source_connections.iter().map(|c| (o.common.id.clone(), c.clone())));
        connections(&o.children, out);
    }
}

pub(crate) fn new_connection(ids: &mut IdGen, source: &str, target: &str, relationship: &str) -> Connection {
    Connection {
        common: Common { id: ids.next_id(), ..Default::default() },
        kind: "Connection".into(),
        source: source.to_string(),
        target: target.to_string(),
        archimate_relationship: Some(relationship.to_string()),
        ..Default::default()
    }
}

/// `createNewConnectionCommands`: connections for existing relationships between `parent` and each
/// of `children` (diagram object ids, already nested in `parent`), in Archi's order.
///
/// Per child and direction: if no relationship parent -> child has a connection parent -> child,
/// one is added for every such relationship (same for child -> parent). Then relationships from
/// the parent's element to a relationship shown by a connection of one of the parent's children get
/// a connection from the parent. (Archi also does this for relationships *from* a relationship to
/// the parent, but connects them the wrong way round, parent -> connection; Beam leaves that out.)
pub fn missing_connections(model: &Model, parent: &str, children: &[String], ids: &mut IdGen) -> Vec<Op> {
    let Some((diagram, parent_obj)) = find_object(model, parent) else { return Vec::new() };
    let Some(pe) = parent_obj.archimate_element.as_deref() else { return Vec::new() };
    let mut existing = Vec::new();
    connections(&diagram.children, &mut existing);
    let has = |src: &str, tgt: &str, rel: &str| {
        existing.iter().any(|(_, c)| c.source == src && c.target == tgt && c.archimate_relationship.as_deref() == Some(rel))
    };
    let rels: Vec<&Relationship> = model.relationships().collect();

    let mut ops = Vec::new();
    let mut add = |ops: &mut Vec<Op>, owner: &str, target: &str, rel: &str| {
        ops.push(Op::InsertConnection {
            owner: owner.to_string(),
            index: None,
            target_index: None,
            connection: new_connection(ids, owner, target, rel),
        });
    };

    for child in children {
        let Some((_, child_obj)) = find_object(model, child) else { continue };
        let Some(ce) = child_obj.archimate_element.as_deref() else { continue };
        for (from, to, src_obj, tgt_obj) in [(pe, ce, parent, child.as_str()), (ce, pe, child.as_str(), parent)] {
            let between: Vec<&&Relationship> = rels.iter().filter(|r| r.source == from && r.target == to).collect();
            if !between.iter().any(|r| has(src_obj, tgt_obj, &r.common.id)) {
                for r in between {
                    add(&mut ops, src_obj, tgt_obj, &r.common.id);
                }
            }
        }
    }

    // Relationship parent -> relationship, where the target relationship is drawn by a connection
    // attached to one of the parent's children (`findConnection`: source connections first, then targets).
    for r in rels.iter().filter(|r| r.source == pe) {
        if !rels.iter().any(|t| t.common.id == r.target) {
            continue;
        }
        let shown_by = |c: &Connection| c.archimate_relationship.as_deref() == Some(r.target.as_str());
        let found = parent_obj.children.iter().find_map(|o| {
            o.source_connections.iter().find(|c| shown_by(c)).or_else(|| {
                o.target_connections
                    .iter()
                    .filter_map(|id| existing.iter().find(|(_, c)| &c.common.id == id))
                    .map(|(_, c)| c)
                    .find(|c| c.target == o.common.id && shown_by(c))
            })
        });
        if let Some(dmc) = found {
            if !has(parent, &dmc.common.id, &r.common.id) {
                add(&mut ops, parent, &dmc.common.id, &r.common.id);
            }
        }
    }
    ops
}
