//! The names a query can use for types: node labels, relationship types, and the nearest known name
//! for a wrong one.

use super::ast::Name;
use super::{Code, Fault};
use crate::catalog;
use crate::rules::RELATIONSHIPS;

/// The type of the relationship from a concept to a view that shows it.
pub const IN_VIEW: &str = "IN_VIEW";
const SUFFIX: &str = "Relationship";

/// A set of types, one bit each: the element types, the relationship types, views, `IN_VIEW`, and
/// one bit each for elements and relationships of a type Beam does not know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Kinds(pub u128);

const FIRST_RELATIONSHIP: u32 = 80;
const RELATIONSHIP_BITS: u128 = 0xffff << FIRST_RELATIONSHIP;
const OTHER_ELEMENT: u32 = FIRST_RELATIONSHIP - 1;
const OTHER_RELATIONSHIP: u32 = FIRST_RELATIONSHIP + 15;
const VIEW: u32 = 100;
const MEMBERSHIP: u32 = 101;

impl Kinds {
    pub const ELEMENTS: Kinds = Kinds((1 << FIRST_RELATIONSHIP) - 1);
    pub const RELATIONSHIPS: Kinds = Kinds(RELATIONSHIP_BITS);
    pub const VIEWS: Kinds = Kinds(1 << VIEW);
    pub const IN_VIEW: Kinds = Kinds(1 << MEMBERSHIP);
    /// What a node without a label can be.
    pub const NODES: Kinds = Kinds(Self::ELEMENTS.0 | Self::RELATIONSHIPS.0 | Self::VIEWS.0);

    pub fn has(self, other: Kinds) -> bool {
        self.0 & other.0 != 0
    }

    pub fn and(self, other: Kinds) -> Kinds {
        Kinds(self.0 & other.0)
    }

    pub fn or(self, other: Kinds) -> Kinds {
        Kinds(self.0 | other.0)
    }
}

/// Every concept type with its bit.
pub fn kinds_by_name() -> impl Iterator<Item = (&'static str, Kinds)> {
    let elements = catalog::element_types().enumerate().map(|(i, t)| (t.kind, Kinds(1 << i)));
    let relationships = RELATIONSHIPS.iter().enumerate().map(|(i, r)| (*r, Kinds(1 << (FIRST_RELATIONSHIP + i as u32))));
    elements.chain(relationships)
}

/// The bit for a type that is not in [`kinds_by_name`] (a file from a newer Archi).
pub fn unknown_kind(name: &str) -> Kinds {
    Kinds(1 << if name.ends_with(SUFFIX) { OTHER_RELATIONSHIP } else { OTHER_ELEMENT })
}

/// Layers as Archi's folders have them, physical elements in the technology layer. The Physical
/// layer is also there by itself.
const LAYERS: [(&str, &str); 6] = [
    ("StrategyLayer", "strategy"),
    ("BusinessLayer", "business"),
    ("ApplicationLayer", "application"),
    ("TechnologyLayer", "technology"),
    ("MotivationLayer", "motivation"),
    ("ImplementationLayer", "implementation_migration"),
];
const PHYSICAL_LAYER: &str = "PhysicalLayer";
const PHYSICAL: [&str; 4] = ["Equipment", "Facility", "DistributionNetwork", "Material"];

/// The layer labels of an element type.
pub fn layers_of(kind: &str) -> Vec<&'static str> {
    let folder = catalog::element_type(kind).map(|t| t.folder);
    let mut out: Vec<&str> = LAYERS.iter().filter(|(_, f)| Some(*f) == folder).map(|(name, _)| *name).collect();
    if PHYSICAL.contains(&kind) {
        out.push(PHYSICAL_LAYER);
    }
    out
}

fn relationship_name(name: &str) -> Option<&'static str> {
    RELATIONSHIPS.iter().copied().find(|r| *r == name || r.strip_suffix(SUFFIX) == Some(name))
}

fn relationship_names() -> impl Iterator<Item = &'static str> {
    RELATIONSHIPS.iter().map(|r| r.strip_suffix(SUFFIX).unwrap_or(r)).chain([SUFFIX])
}

fn label_names() -> impl Iterator<Item = &'static str> {
    catalog::element_types().map(|t| t.kind).chain(LAYERS.iter().map(|(name, _)| *name)).chain([PHYSICAL_LAYER, "Element", "View"]).chain(RELATIONSHIPS)
}

/// The types a node label stands for.
fn label(name: &str) -> Option<Kinds> {
    match name {
        "Element" => return Some(Kinds::ELEMENTS),
        SUFFIX => return Some(Kinds::RELATIONSHIPS),
        "View" => return Some(Kinds::VIEWS),
        _ => {}
    }
    let wanted: Vec<&str> = if name == PHYSICAL_LAYER {
        PHYSICAL.to_vec()
    } else if let Some((_, folder)) = LAYERS.iter().find(|(layer, _)| *layer == name) {
        catalog::element_types().filter(|t| t.folder == *folder).map(|t| t.kind).collect()
    } else {
        vec![relationship_name(name).unwrap_or(name)]
    };
    let found = kinds_by_name().filter(|(k, _)| wanted.contains(k)).fold(Kinds::default(), |all, (_, k)| all.or(k));
    (found != Kinds::default()).then_some(found)
}

/// The nodes that `labels` accept; none given = every node.
pub fn node_kinds(labels: &[Name]) -> Result<Kinds, Fault> {
    if labels.is_empty() {
        return Ok(Kinds::NODES);
    }
    let mut all = Kinds::default();
    for name in labels {
        let Some(k) = label(&name.text) else {
            let message = if name.text == IN_VIEW {
                "IN_VIEW is a relationship, not a node: (n)-[:IN_VIEW]->(v:View).".to_string()
            } else {
                format!("There is no element type, layer or relationship type “{}”.", name.text)
            };
            return Err(Fault::at(Code::UnknownName, name.span, message).suggest(&name.text, label_names()));
        };
        all = all.or(k);
    }
    Ok(all)
}

/// The relationships that `types` accept; none given = every ArchiMate relationship, not `IN_VIEW`.
pub fn relationship_kinds(types: &[Name]) -> Result<Kinds, Fault> {
    if types.is_empty() {
        return Ok(Kinds::RELATIONSHIPS);
    }
    let mut all = Kinds::default();
    for name in types {
        all = all.or(match name.text.as_str() {
            IN_VIEW => Kinds::IN_VIEW,
            SUFFIX => Kinds::RELATIONSHIPS,
            text => match relationship_name(text) {
                Some(kind) => label(kind).unwrap_or_default(),
                None => {
                    let what = if label(text).is_some() { "is a label for nodes, not a relationship type" } else { "is not a relationship type" };
                    let message = format!("“{text}” {what}.");
                    return Err(Fault::at(Code::UnknownName, name.span, message).suggest(text, relationship_names().chain([IN_VIEW])));
                }
            },
        });
    }
    Ok(all)
}

/// The name most like `word`: equal but for upper and lower case, or a few letters away.
pub fn nearest<'a>(word: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let word: Vec<char> = word.to_lowercase().chars().take(65).collect();
    if word.is_empty() || word.len() > 64 {
        return None;
    }
    let most = (word.len() / 3).max(1);
    let near = names.map(|name| (distance(&word, &name.to_lowercase().chars().collect::<Vec<_>>()), name)).min_by_key(|(d, _)| *d)?;
    (near.0 <= most).then(|| near.1.to_string())
}

/// Letters to insert, remove, replace or swap with the next (optimal string alignment).
fn distance(a: &[char], b: &[char]) -> usize {
    let mut before: Vec<usize> = Vec::new();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut next = vec![i];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (row[j - 1] + same).min(row[j] + 1).min(next[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(before[j - 2] + 1);
            }
            next.push(d);
        }
        before = std::mem::replace(&mut row, next);
    }
    row[b.len()]
}
