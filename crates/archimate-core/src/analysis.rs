//! Analysis over the model's relationships (backlog 27): Archi's Navigator tree and, beyond it, a
//! breadth-first neighbourhood by depth (N1, N2, …) with direction and type filters.
//!
//! The navigator follows Archi's `NavigatorViewer` content provider exactly
//! (knowledge/archi-internals/analysis.md). The neighbourhood is Beam's own; when a graph query
//! language is chosen (backlog 23), these parameters become a generated query over the same
//! traversal.

use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};

pub use crate::index::Direction;
use crate::index::{with_index, Indexed, Kind, Neighbour};
use crate::model::*;

#[derive(Debug, Clone, Serialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    /// Concept type (`BusinessActor`, `ServingRelationship`, …).
    pub kind: String,
    /// The navigator shows a node expandable (Archi `hasChildren`).
    pub has_children: bool,
}

fn node_of(at: Indexed, id: &str, down: bool) -> Option<Node> {
    let kind = at.concept_type(id)?.to_string();
    let name = at.common(id)?.name.clone().unwrap_or_default();
    // A relationship always has the end it leads to below it.
    let has_children = at.relationship_ends(id).is_some() || (if down { at.outgoing(id).len() } else { at.incoming(id).len() }) > 0;
    Some(Node { id: id.to_string(), name, kind, has_children })
}

/// As [`navigator_children_indexed`] for a model without an index: builds one.
pub fn navigator_children(model: &Model, id: &str, down: bool) -> Vec<String> {
    with_index(model, |at| navigator_children_indexed(at, id, down))
}

/// Archi's Navigator (`NavigatorViewer.NavigatorViewerContentProvider.getChildren`): with "Down"
/// (show target relations) an element's children are the relationships it is the source of; a
/// relationship's children are the relationships whose source it is, then its target. "Up" is the
/// mirror image. Lists in model order (EMF `getSourceRelationships` / `getTargetRelationships`).
pub fn navigator_children_indexed(at: Indexed, id: &str, down: bool) -> Vec<String> {
    if !at.is_concept(id) {
        return Vec::new();
    }
    let direction = if down { Direction::Out } else { Direction::In };
    let mut out: Vec<String> = at.neighbours(id, direction, |_| true).iter().map(|n| n.relationship.to_string()).collect();
    if let Some((_, source, target)) = at.relationship_ends(id) {
        out.push(if down { target } else { source }.to_string());
    }
    out
}

/// As [`navigator_indexed`] for a model without an index: builds one.
pub fn navigator(model: &Model, id: &str, down: bool) -> Vec<Node> {
    with_index(model, |at| navigator_indexed(at, id, down))
}

/// The navigator's children as display nodes.
pub fn navigator_indexed(at: Indexed, id: &str, down: bool) -> Vec<Node> {
    navigator_children_indexed(at, id, down).iter().filter_map(|c| node_of(at, c, down)).collect()
}

/// The navigator's root (the selected concept).
pub fn navigator_root_indexed(at: Indexed, id: &str, down: bool) -> Option<Node> {
    node_of(at, id, down)
}

/// What to follow from the start concepts.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct NeighbourQuery {
    pub start: Vec<String>,
    /// How many relationship steps (N1 … Nk); at least 1.
    pub depth: u32,
    pub direction: Direction,
    /// Only these relationship types are followed (empty = all).
    pub relationship_kinds: Vec<String>,
    /// Elements of these types are neither reached nor passed through.
    pub exclude_element_kinds: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Reached {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Steps from the nearest start concept (0 = a start concept).
    pub depth: u32,
    /// The relationship it was first reached over, and from which concept.
    pub via: Option<String>,
    pub from: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Neighbourhood {
    /// Start concepts first, then by depth; within a depth in the order found.
    pub concepts: Vec<Reached>,
    /// Every relationship followed (between reached concepts).
    pub relationships: Vec<String>,
}

/// As [`neighbourhood_indexed`] for a model without an index: builds one.
pub fn neighbourhood(model: &Model, q: &NeighbourQuery) -> Neighbourhood {
    with_index(model, |at| neighbourhood_indexed(at, q))
}

/// Breadth-first over relationships. A relationship can itself be an end of another relationship
/// (ArchiMate allows relationships to relationships), so it is a concept that can be reached too.
/// Each concept is visited once (cycles and self-loops end there).
pub fn neighbourhood_indexed(at: Indexed, q: &NeighbourQuery) -> Neighbourhood {
    let one_of = |kinds: &[String], kind: &str| kinds.iter().any(|k| k == kind);
    let wanted = |kind: &str| q.relationship_kinds.is_empty() || one_of(&q.relationship_kinds, kind);
    let excluded = |id: &str| at.kind(id) == Some(Kind::Element) && at.concept_type(id).is_some_and(|kind| one_of(&q.exclude_element_kinds, kind));
    let describe = |id: &str| -> Option<(String, String)> { Some((at.common(id)?.name.clone().unwrap_or_default(), at.concept_type(id)?.to_string())) };

    let mut seen: HashSet<String> = HashSet::new();
    let mut concepts = Vec::new();
    let mut followed: Vec<String> = Vec::new();
    let mut followed_set: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<(String, u32)> = VecDeque::new();
    for s in &q.start {
        if let Some((name, kind)) = describe(s) {
            if seen.insert(s.clone()) {
                concepts.push(Reached { id: s.clone(), name, kind, depth: 0, via: None, from: None });
                queue.push_back((s.clone(), 0));
            }
        }
    }
    let max = q.depth.max(1);
    while let Some((id, d)) = queue.pop_front() {
        if d >= max {
            continue;
        }
        for Neighbour { relationship: rel, other, .. } in at.neighbours(&id, q.direction, wanted) {
            if excluded(other) {
                continue;
            }
            if followed_set.insert(rel.to_string()) {
                followed.push(rel.to_string());
            }
            if seen.insert(other.to_string()) {
                if let Some((name, kind)) = describe(other) {
                    concepts.push(Reached { id: other.to_string(), name, kind, depth: d + 1, via: Some(rel.to_string()), from: Some(id.clone()) });
                    queue.push_back((other.to_string(), d + 1));
                }
            }
        }
    }
    Neighbourhood { concepts, relationships: followed }
}
