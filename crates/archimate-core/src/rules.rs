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

use serde::{Deserialize, Serialize};

use crate::index::{Indexed, ModelIndex};
use crate::model::{Model, Relationship};

mod generated {
    include!(concat!(env!("OUT_DIR"), "/relationships_generated.rs"));
}
use generated::MATRIX;
pub use generated::{CONCEPTS, RELATIONSHIPS};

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
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Issue {
    pub relationship_id: String,
    pub relationship_kind: String,
    pub source: String,
    pub target: String,
    #[serde(flatten)]
    pub violation: Violation,
}

/// Concept-level rule checker over one model. Reads concept types and the relationships of each
/// concept (Archi's transient `getSourceRelationships` / `getTargetRelationships`) from an id index:
/// the editor's own ([`Rules::indexed`]), or one built for the purpose ([`Rules::new`]).
pub struct Rules<'a> {
    model: &'a Model,
    index: IndexRef<'a>,
}

enum IndexRef<'a> {
    Owned(Box<ModelIndex>),
    Borrowed(&'a ModelIndex),
}

/// A relationship as the rules see it.
#[derive(Clone, Copy)]
struct Rel<'r> {
    id: &'r str,
    kind: &'r str,
    source: &'r str,
    target: &'r str,
}

/// Archi exempts Aggregation/Composition from a Grouping or Location from the junction rules.
fn grouping_or_location_structural(source_kind: &str, relationship_kind: &str) -> bool {
    matches!(source_kind, "Grouping" | "Location") && matches!(relationship_kind, "AggregationRelationship" | "CompositionRelationship")
}

impl<'a> Rules<'a> {
    /// Rules for a model without an editor: builds an id index first (linear in the model size).
    pub fn new(model: &'a Model) -> Self {
        Rules { model, index: IndexRef::Owned(Box::new(ModelIndex::build(model))) }
    }

    /// Rules over an indexed model (the editor's): nothing to build.
    pub fn indexed(at: Indexed<'a>) -> Self {
        Rules { model: at.model, index: IndexRef::Borrowed(at.index) }
    }

    fn at(&self) -> Indexed<'_> {
        let index = match &self.index {
            IndexRef::Owned(i) => i,
            IndexRef::Borrowed(i) => *i,
        };
        Indexed { model: self.model, index }
    }

    fn kind(&self, id: &str) -> Result<&str, Violation> {
        self.at().concept_type(id).ok_or_else(|| Violation::DanglingReference { id: id.to_string() })
    }

    fn kind_or_empty(&self, id: &str) -> &str {
        self.at().concept_type(id).unwrap_or("")
    }

    fn rels<'s>(&'s self, ids: impl Iterator<Item = &'s str> + 's, ignore: Option<&'s str>) -> impl Iterator<Item = Rel<'s>> + 's {
        let at = self.at();
        ids.filter(move |id| Some(*id) != ignore).filter_map(move |id| at.relationship_ends(id).map(|(kind, source, target)| Rel { id, kind, source, target }))
    }

    fn outgoing<'s>(&'s self, id: &str, ignore: Option<&'s str>) -> impl Iterator<Item = Rel<'s>> + 's {
        self.rels(self.at().outgoing(id), ignore)
    }

    fn incoming<'s>(&'s self, id: &str, ignore: Option<&'s str>) -> impl Iterator<Item = Rel<'s>> + 's {
        self.rels(self.at().incoming(id), ignore)
    }

    fn touches(&self, concept: &str, relationship_id: &str, ignore: Option<&str>) -> bool {
        self.outgoing(concept, ignore).chain(self.incoming(concept, ignore)).any(|r| r.id == relationship_id)
    }

    /// Junction same-type rule (`isValidRelationshipStart` / `isValidRelationship` in Archi).
    fn junction_same_type(&self, junction: &str, kind: &str, ignore: Option<&str>) -> Result<(), Violation> {
        for r in self.outgoing(junction, ignore).chain(self.incoming(junction, ignore)) {
            if grouping_or_location_structural(self.kind_or_empty(r.source), r.kind) {
                continue;
            }
            if r.kind != kind {
                return Err(Violation::JunctionMixedTypes { junction: junction.to_string(), other: r.id.to_string() });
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
        if (is_relationship_kind(src_kind) && self.touches(target, source, ignore)) || (is_relationship_kind(tgt_kind) && self.touches(source, target, ignore))
        {
            return Err(Violation::OwnEndpoint);
        }

        if src_kind == JUNCTION {
            for r in self.incoming(source, ignore) {
                if !is_allowed(self.kind_or_empty(r.source), tgt_kind, kind) {
                    return Err(Violation::JunctionIndirect { junction: source.to_string(), via: r.id.to_string() });
                }
            }
            self.junction_same_type(source, kind, ignore)?;
        }

        if tgt_kind == JUNCTION && !grouping_or_location_structural(src_kind, kind) {
            for r in self.outgoing(target, ignore) {
                if !is_allowed(src_kind, self.kind_or_empty(r.target), kind) {
                    return Err(Violation::JunctionIndirect { junction: target.to_string(), via: r.id.to_string() });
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

    /// Would Archi allow a relationship of `kind` from `source` (an id) to a concept of type
    /// `target_kind` that does not exist yet? The Magic Connector asks this with a fresh concept
    /// (`isValidRelationship(source, IArchimateFactory.create(type), kind)`): a new concept has no
    /// relationships, so only the junction rules on the source side and the matrix apply.
    pub fn check_new_target(&self, source: &str, target_kind: &str, kind: &str) -> Result<(), Violation> {
        let src_kind = self.kind(source)?;
        for k in [src_kind, target_kind] {
            if concept_index(k).is_none() {
                return Err(Violation::UnknownType { kind: k.to_string() });
            }
        }
        if relationship_bit(kind).is_none() {
            return Err(Violation::UnknownType { kind: kind.to_string() });
        }
        if src_kind == JUNCTION {
            for r in self.incoming(source, None) {
                if !is_allowed(self.kind_or_empty(r.source), target_kind, kind) {
                    return Err(Violation::JunctionIndirect { junction: source.to_string(), via: r.id.to_string() });
                }
            }
            self.junction_same_type(source, kind, None)?;
        }
        if is_allowed(src_kind, target_kind, kind) {
            Ok(())
        } else {
            Err(Violation::NotAllowed)
        }
    }

    /// `ArchimateModelUtils.isValidRelationshipStart`: may a relationship of `kind` start at
    /// `source` at all (some target type allows it; a junction keeps one type)?
    pub fn valid_start(&self, source: &str, kind: &str) -> bool {
        let Ok(src_kind) = self.kind(source) else { return false };
        if src_kind == JUNCTION && self.junction_same_type(source, kind, None).is_err() {
            return false;
        }
        CONCEPTS.iter().any(|t| is_allowed(src_kind, t, kind))
    }
}

/// Every relationship in the model that Archi would refuse to create as it stands.
pub fn validate(model: &Model) -> Vec<Issue> {
    validate_with(&Rules::new(model))
}

/// As [`validate`], with rules that already have an index (the editor's).
pub fn validate_with(rules: &Rules) -> Vec<Issue> {
    let mut junctions = HashMap::new();
    rules
        .model
        .relationships()
        .filter_map(|r| {
            check_existing(rules, r, &mut junctions).err().map(|violation| Issue {
                relationship_id: r.common.id.clone(),
                relationship_kind: r.kind.clone(),
                source: r.source.clone(),
                target: r.target.clone(),
                violation,
            })
        })
        .collect()
}

/// What the junction rules ask about the relationships of a junction: the first one of each sort.
/// Without it every relationship of a junction would be compared with all others there.
struct Junction<'r> {
    /// By type, but for those the junction rules exempt; two types say it all.
    types: Vec<Rel<'r>>,
    /// By the type of the concept they come from, and of the one they go to.
    from: Vec<(&'r str, &'r str)>,
    to: Vec<(&'r str, &'r str)>,
}

impl<'r> Junction<'r> {
    fn new(rules: &'r Rules, id: &str) -> Self {
        let mut j = Junction { types: Vec::new(), from: Vec::new(), to: Vec::new() };
        let mut incoming = false;
        for ids in [rules.at().outgoing(id).collect::<Vec<_>>(), rules.at().incoming(id).collect()] {
            for r in rules.rels(ids.into_iter(), None) {
                let source = rules.kind_or_empty(r.source);
                if !grouping_or_location_structural(source, r.kind) && j.types.len() < 2 && !j.types.iter().any(|t| t.kind == r.kind) {
                    j.types.push(r);
                }
                let (list, other) = if incoming { (&mut j.from, source) } else { (&mut j.to, rules.kind_or_empty(r.target)) };
                if !list.iter().any(|(kind, _)| concept_index(kind) == concept_index(other)) {
                    list.push((other, r.id));
                }
            }
            incoming = true;
        }
        j
    }

    fn same_type(&self, id: &str, kind: &str) -> Result<(), Violation> {
        match self.types.iter().find(|t| t.kind != kind) {
            Some(t) => Err(Violation::JunctionMixedTypes { junction: id.to_string(), other: t.id.to_string() }),
            None => Ok(()),
        }
    }
}

/// [`Rules::check_ignoring`] for a relationship of the model that ignores itself.
fn check_existing<'r>(rules: &'r Rules, r: &'r Relationship, junctions: &mut HashMap<&'r str, Junction<'r>>) -> Result<(), Violation> {
    let (source, target) = (rules.kind_or_empty(&r.source), rules.kind_or_empty(&r.target));
    let known = |kind: &str| concept_index(kind).is_some() && !is_relationship_kind(kind);
    if (source != JUNCTION && target != JUNCTION) || r.source == r.target || !known(source) || !known(target) || relationship_bit(&r.kind).is_none() {
        return rules.check_ignoring(&r.source, &r.target, &r.kind, Some(&r.common.id));
    }
    let indirect = |junction: &str, via: &str| Err(Violation::JunctionIndirect { junction: junction.to_string(), via: via.to_string() });
    if source == JUNCTION {
        let j = junctions.entry(&r.source).or_insert_with(|| Junction::new(rules, &r.source));
        if let Some((_, via)) = j.from.iter().find(|(kind, _)| !is_allowed(kind, target, &r.kind)) {
            return indirect(&r.source, via);
        }
        j.same_type(&r.source, &r.kind)?;
    }
    if target == JUNCTION && !grouping_or_location_structural(source, &r.kind) {
        let j = junctions.entry(&r.target).or_insert_with(|| Junction::new(rules, &r.target));
        if let Some((_, via)) = j.to.iter().find(|(kind, _)| !is_allowed(source, kind, &r.kind)) {
            return indirect(&r.target, via);
        }
        j.same_type(&r.target, &r.kind)?;
    }
    if is_allowed(source, target, &r.kind) {
        Ok(())
    } else {
        Err(Violation::NotAllowed)
    }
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

    /// Looking at a junction once finds what comparing each of its relationships with all others does.
    #[test]
    fn the_junction_rules_are_the_same_for_a_whole_model() {
        use crate::model::{Common, Element, Folder, Item};
        const KINDS: [&str; 5] = ["Junction", "Grouping", "BusinessActor", "Node", "Nonsense"];
        const TYPES: [&str; 4] = ["AssociationRelationship", "FlowRelationship", "CompositionRelationship", "NonsenseRelationship"];
        let mut n = 7u64;
        let mut below = |max: usize| {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (n >> 33) as usize % max
        };
        let mut found = 0;
        for _ in 0..300 {
            let common = |id: String| Common { id, ..Default::default() };
            let mut items: Vec<Item> =
                (0..5).map(|i| Item::Element(Box::new(Element { common: common(format!("e{i}")), kind: KINDS[below(KINDS.len())].into() }))).collect();
            for i in 0..8 {
                let mut end = || if below(9) == 0 { format!("r{}", below(8)) } else { format!("e{}", below(6)) };
                let (source, target) = (end(), end());
                items.push(Item::Relationship(Box::new(Relationship {
                    common: common(format!("r{i}")),
                    kind: TYPES[below(TYPES.len())].into(),
                    source,
                    target,
                })));
            }
            let model = Model { folders: vec![Folder { items, ..Default::default() }], ..Default::default() };
            let rules = Rules::new(&model);
            let mut junctions = HashMap::new();
            for r in model.relationships() {
                let expected = rules.check_ignoring(&r.source, &r.target, &r.kind, Some(&r.common.id));
                assert_eq!(check_existing(&rules, r, &mut junctions), expected, "{r:?}");
                found += usize::from(matches!(expected, Err(Violation::JunctionMixedTypes { .. } | Violation::JunctionIndirect { .. })));
            }
        }
        assert!(found > 100, "{found}");
    }
}
