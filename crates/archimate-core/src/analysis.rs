//! Analysis over the model's relationships (backlog 27): Archi's Navigator tree and, beyond it, a
//! breadth-first neighbourhood by depth (N1, N2, …) with direction and type filters.
//!
//! The navigator follows Archi's `NavigatorViewer` content provider exactly
//! (knowledge/archi-internals/analysis.md). The neighbourhood is Beam's own; when a graph query
//! language is chosen (backlog 23), these parameters become a generated query over the same
//! traversal.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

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

fn node_of(model: &Model, id: &str, down: bool) -> Option<Node> {
    let (name, kind) = if let Some(e) = model.element(id) {
        (e.common.name.clone(), e.kind.clone())
    } else {
        let r = model.relationships().find(|r| r.common.id == id)?;
        (r.common.name.clone(), r.kind.clone())
    };
    Some(Node { id: id.to_string(), name: name.unwrap_or_default(), kind, has_children: !navigator_children(model, id, down).is_empty() })
}

/// Archi's Navigator (`NavigatorViewer.NavigatorViewerContentProvider.getChildren`): with "Down"
/// (show target relations) an element's children are the relationships it is the source of; a
/// relationship's children are the relationships whose source it is, then its target. "Up" is the
/// mirror image. Lists in model order (EMF `getSourceRelationships` / `getTargetRelationships`).
pub fn navigator_children(model: &Model, id: &str, down: bool) -> Vec<String> {
    let rels = |as_source: bool| -> Vec<String> {
        model.relationships().filter(|r| if as_source { r.source == id } else { r.target == id }).map(|r| r.common.id.clone()).collect()
    };
    if let Some(r) = model.relationships().find(|r| r.common.id == id) {
        let mut out = rels(down);
        out.push(if down { r.target.clone() } else { r.source.clone() });
        return out;
    }
    if model.element(id).is_some() {
        return rels(down);
    }
    Vec::new()
}

/// The navigator's children as display nodes.
pub fn navigator(model: &Model, id: &str, down: bool) -> Vec<Node> {
    navigator_children(model, id, down).iter().filter_map(|c| node_of(model, c, down)).collect()
}

/// The navigator's root (the selected concept).
pub fn navigator_root(model: &Model, id: &str, down: bool) -> Option<Node> {
    node_of(model, id, down)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Direction {
    #[default]
    Out,
    In,
    Both,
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

/// Breadth-first over relationships. A relationship can itself be an end of another relationship
/// (ArchiMate allows relationships to relationships), so it is a concept that can be reached too.
/// Each concept is visited once (cycles and self-loops end there).
pub fn neighbourhood(model: &Model, q: &NeighbourQuery) -> Neighbourhood {
    let rels: Vec<&Relationship> = model.relationships().filter(|r| q.relationship_kinds.is_empty() || q.relationship_kinds.contains(&r.kind)).collect();
    let excluded = |id: &str| model.element(id).is_some_and(|e| q.exclude_element_kinds.contains(&e.kind));
    let describe = |id: &str| -> Option<(String, String)> {
        if let Some(e) = model.element(id) {
            return Some((e.common.name.clone().unwrap_or_default(), e.kind.clone()));
        }
        model.relationships().find(|r| r.common.id == id).map(|r| (r.common.name.clone().unwrap_or_default(), r.kind.clone()))
    };
    // Adjacency in model order: concept -> [(relationship, other end)].
    let mut out: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    let mut inc: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    for r in &rels {
        out.entry(&r.source).or_default().push((&r.common.id, &r.target));
        inc.entry(&r.target).or_default().push((&r.common.id, &r.source));
    }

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
        let mut steps: Vec<(&str, &str)> = Vec::new();
        if q.direction != Direction::In {
            steps.extend(out.get(id.as_str()).into_iter().flatten().copied());
        }
        if q.direction != Direction::Out {
            steps.extend(inc.get(id.as_str()).into_iter().flatten().copied());
        }
        for (rel, other) in steps {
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
