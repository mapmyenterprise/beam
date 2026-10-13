//! ArchiMate relationship validity, ported from Archi 5.10.
//!
//! - Type level: the matrix from `data/relationships.xml` (`RelationshipsMatrix.isValidRelationship`).
//! - Concept level: [`Rules::check`] adds Archi's extra rules from
//!   `ArchimateModelUtils.isValidRelationship`: no relationship between a relationship and its own
//!   endpoints, and the one-hop Junction rules.
//!
//! Archi enforces these only when editing, never on load, so models can contain invalid
//! relationships. [`validate`] reports them instead of rejecting the file.
//! See knowledge/archi-internals/relationship-rules.md.

use std::collections::HashMap;

use serde::Serialize;

use crate::model::{Model, Relationship};

mod generated {
    include!(concat!(env!("OUT_DIR"), "/relationships_generated.rs"));
}
pub use generated::{CONCEPTS, RELATIONSHIPS};
use generated::MATRIX;

const JUNCTION: &str = "Junction";

fn is_relationship_kind(kind: &str) -> bool {
    kind.ends_with("Relationship")
}

/// Row/column of a concept type in the matrix. Every relationship type folds onto the
/// pseudo concept `Relationship`, as in `RelationshipsMatrix.getMapEClass`.
fn concept_index(kind: &str) -> Option<usize> {
    let key = if is_relationship_kind(kind) { "Relationship" } else { kind };
    CONCEPTS.iter().position(|c| *c == key)
}

fn relationship_bit(kind: &str) -> Option<usize> {
    RELATIONSHIPS.iter().position(|r| *r == kind)
}

/// Type-level check, like jArchi's `$.model.isAllowedRelationship`. Unknown types are not allowed.
pub fn is_allowed(source_kind: &str, target_kind: &str, relationship_kind: &str) -> bool {
    match (concept_index(source_kind), concept_index(target_kind), relationship_bit(relationship_kind)) {
        (Some(s), Some(t), Some(r)) => MATRIX[s][t] & (1 << r) != 0,
        _ => false,
    }
}

/// All relationship types allowed between two concept types, in Archi's menu order.
pub fn allowed_relationships(source_kind: &str, target_kind: &str) -> Vec<&'static str> {
    RELATIONSHIPS.iter().copied().filter(|r| is_allowed(source_kind, target_kind, r)).collect()
}

/// Why a relationship is not allowed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum Violation {
    /// Source or target id does not exist in the model.
    DanglingReference { id: String },
    /// Source, target or relationship type is not an ArchiMate 3.2 type Archi knows.
    UnknownType { kind: String },
    /// A relationship connected to one of its own endpoints.
    OwnEndpoint,
    /// The matrix does not allow this type between the two concept types.
    NotAllowed,
    /// Through the junction, the relationship would link two concepts the matrix does not allow.
    /// `via` is the relationship on the other side of the junction.
    JunctionIndirect { junction: String, via: String },
    /// All relationships on a junction must have the same type.
    JunctionMixedTypes { junction: String, other: String },
}

/// An invalid relationship found in a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub relationship_id: String,
    pub relationship_kind: String,
    pub source: String,
    pub target: String,
    #[serde(flatten)]
    pub violation: Violation,
}

/// Concept-level rule checker over one model (builds the reverse indexes Archi keeps transiently).
pub struct Rules<'a> {
    kinds: HashMap<&'a str, &'a str>,
    rels: Vec<&'a Relationship>,
    by_source: HashMap<&'a str, Vec<usize>>,
    by_target: HashMap<&'a str, Vec<usize>>,
}

/// Archi exempts Aggregation/Composition from a Grouping or Location from the junction rules.
fn grouping_or_location_structural(source_kind: &str, relationship_kind: &str) -> bool {
    matches!(source_kind, "Grouping" | "Location")
        && matches!(relationship_kind, "AggregationRelationship" | "CompositionRelationship")
}

impl<'a> Rules<'a> {
    pub fn new(model: &'a Model) -> Self {
        let mut kinds: HashMap<&str, &str> = model.elements().map(|e| (e.common.id.as_str(), e.kind.as_str())).collect();
        let rels: Vec<&Relationship> = model.relationships().collect();
        let mut by_source: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_target: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, r) in rels.iter().enumerate() {
            kinds.insert(r.common.id.as_str(), r.kind.as_str());
            by_source.entry(r.source.as_str()).or_default().push(i);
            by_target.entry(r.target.as_str()).or_default().push(i);
        }
        Rules { kinds, rels, by_source, by_target }
    }

    fn kind(&self, id: &str) -> Result<&'a str, Violation> {
        self.kinds.get(id).copied().ok_or_else(|| Violation::DanglingReference { id: id.to_string() })
    }

    fn outgoing(&self, id: &str, ignore: Option<&str>) -> impl Iterator<Item = &'a Relationship> + '_ {
        let ignore = ignore.map(str::to_owned);
        self.by_source
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| self.rels[i])
            .filter(move |r| Some(r.common.id.as_str()) != ignore.as_deref())
    }

    fn incoming(&self, id: &str, ignore: Option<&str>) -> impl Iterator<Item = &'a Relationship> + '_ {
        let ignore = ignore.map(str::to_owned);
        self.by_target
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| self.rels[i])
            .filter(move |r| Some(r.common.id.as_str()) != ignore.as_deref())
    }

    fn touches(&self, concept: &str, relationship_id: &str, ignore: Option<&str>) -> bool {
        self.outgoing(concept, ignore).chain(self.incoming(concept, ignore)).any(|r| r.common.id == relationship_id)
    }

    /// Junction same-type rule (`isValidRelationshipStart` / `isValidRelationship` in Archi).
    fn junction_same_type(&self, junction: &str, kind: &str, ignore: Option<&str>) -> Result<(), Violation> {
        for r in self.outgoing(junction, ignore).chain(self.incoming(junction, ignore)) {
            let src_kind = self.kinds.get(r.source.as_str()).copied().unwrap_or("");
            if grouping_or_location_structural(src_kind, &r.kind) {
                continue;
            }
            if r.kind != kind {
                return Err(Violation::JunctionMixedTypes { junction: junction.to_string(), other: r.common.id.clone() });
            }
        }
        Ok(())
    }

    /// Would Archi allow a relationship of `kind` from `source` to `target` (ids)?
    pub fn check(&self, source: &str, target: &str, kind: &str) -> Result<(), Violation> {
        self.check_ignoring(source, target, kind, None)
    }

    /// As [`Rules::check`], but treats relationship `ignore` as absent (used to judge an
    /// existing relationship as if it were being created).
    pub fn check_ignoring(&self, source: &str, target: &str, kind: &str, ignore: Option<&str>) -> Result<(), Violation> {
        let src_kind = self.kind(source)?;
        let tgt_kind = self.kind(target)?;
        for k in [src_kind, tgt_kind] {
            if concept_index(k).is_none() {
                return Err(Violation::UnknownType { kind: k.to_string() });
            }
        }
        if relationship_bit(kind).is_none() {
            return Err(Violation::UnknownType { kind: kind.to_string() });
        }

        // hasDirectRelationship
        if (is_relationship_kind(src_kind) && self.touches(target, source, ignore))
            || (is_relationship_kind(tgt_kind) && self.touches(source, target, ignore))
        {
            return Err(Violation::OwnEndpoint);
        }

        if src_kind == JUNCTION {
            for r in self.incoming(source, ignore) {
                let k = self.kinds.get(r.source.as_str()).copied().unwrap_or("");
                if !is_allowed(k, tgt_kind, kind) {
                    return Err(Violation::JunctionIndirect { junction: source.to_string(), via: r.common.id.clone() });
                }
            }
            self.junction_same_type(source, kind, ignore)?;
        }

        if tgt_kind == JUNCTION && !grouping_or_location_structural(src_kind, kind) {
            for r in self.outgoing(target, ignore) {
                let k = self.kinds.get(r.target.as_str()).copied().unwrap_or("");
                if !is_allowed(src_kind, k, kind) {
                    return Err(Violation::JunctionIndirect { junction: target.to_string(), via: r.common.id.clone() });
                }
            }
            self.junction_same_type(target, kind, ignore)?;
        }

        if is_allowed(src_kind, tgt_kind, kind) {
            Ok(())
        } else {
            Err(Violation::NotAllowed)
        }
    }

    /// Relationship types Archi would offer between two concepts (Magic Connector order).
    pub fn valid_relationships(&self, source: &str, target: &str) -> Vec<&'static str> {
        RELATIONSHIPS.iter().copied().filter(|k| self.check(source, target, k).is_ok()).collect()
    }
}

/// Every relationship in the model that Archi would refuse to create as it stands.
pub fn validate(model: &Model) -> Vec<Issue> {
    let rules = Rules::new(model);
    rules
        .rels
        .iter()
        .filter_map(|r| {
            rules.check_ignoring(&r.source, &r.target, &r.kind, Some(&r.common.id)).err().map(|violation| Issue {
                relationship_id: r.common.id.clone(),
                relationship_kind: r.kind.clone(),
                source: r.source.clone(),
                target: r.target.clone(),
                violation,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_has_archi_dimensions() {
        assert_eq!(CONCEPTS.len(), 62);
        assert!(CONCEPTS.contains(&"Junction") && CONCEPTS.contains(&"Relationship"));
    }

    #[test]
    fn known_cells() {
        // Verified against Archi headless (relationship-rules.md §4).
        assert!(!is_allowed("BusinessActor", "BusinessRole", "InfluenceRelationship"));
        assert!(is_allowed("Goal", "Goal", "InfluenceRelationship"));
        assert!(!is_allowed("Node", "ApplicationComponent", "CompositionRelationship"));
        assert!(is_allowed("Node", "SystemSoftware", "CompositionRelationship"));
        // Relationship pseudo concept: association to a relationship.
        assert!(is_allowed("BusinessActor", "ServingRelationship", "AssociationRelationship"));
        assert!(!is_allowed("ServingRelationship", "Junction", "AssociationRelationship"));
    }
}
