//! Would Archi let someone draw the relationships an import brings? The rules are those of
//! [`crate::rules`], asked for many relationships at once: what the relationships of a junction have
//! in common is counted, so a junction with many of them costs no more than its share.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::model::Relationship;
use crate::rules::{is_allowed, Violation};

use super::tree::Tree;

/// A relationship that must not come in as it is.
#[derive(Debug, Clone)]
pub(crate) struct Invalid {
    pub relationship: String,
    pub violation: Violation,
}

const JUNCTION: &str = "Junction";

/// Archi exempts these from the rules of the junction they lead to.
fn structural(source: &str, relationship: &str) -> bool {
    matches!(source, "Grouping" | "Location") && matches!(relationship, "AggregationRelationship" | "CompositionRelationship")
}

/// Relationships of one sort at a junction: how many, and one of them to name.
#[derive(Default)]
struct Group {
    count: usize,
    example: u32,
}

/// The relationships at a junction by their type, and by the type of what is at their other end.
#[derive(Default)]
struct Junction<'t> {
    types: BTreeMap<&'t str, Group>,
    sources: BTreeMap<&'t str, Group>,
    targets: BTreeMap<&'t str, Group>,
}

struct Rules<'t> {
    tree: &'t Tree<'t>,
    junctions: HashMap<&'t str, Junction<'t>>,
}

fn count<'t>(groups: &mut BTreeMap<&'t str, Group>, key: &'t str, at: u32, add: bool) {
    let group = groups.entry(key).or_default();
    if add {
        *group = Group { count: group.count + 1, example: at };
    } else {
        group.count = group.count.saturating_sub(1);
    }
}

impl<'t> Rules<'t> {
    fn kind(&self, id: &str) -> &'t str {
        self.tree.concept(id).unwrap_or_default()
    }

    /// Count relationship `at` at the junctions it touches, or take it off them.
    fn count(&mut self, at: u32, r: &'t Relationship, add: bool) {
        let (source, target) = (self.kind(&r.source), self.kind(&r.target));
        let loose = structural(source, &r.kind);
        if let Some(j) = self.junctions.get_mut(r.source.as_str()) {
            count(&mut j.targets, target, at, add);
            count(&mut j.types, &r.kind, at, add);
        }
        if let Some(j) = self.junctions.get_mut(r.target.as_str()) {
            count(&mut j.sources, source, at, add);
            if !loose {
                count(&mut j.types, &r.kind, at, add);
            }
        }
    }

    /// Is `end` a relationship that ends at `other`?
    fn ends_at(&self, end: &str, other: &str) -> bool {
        self.tree.item(end).and_then(|i| self.tree.relationship(i)).is_some_and(|r| r.source == other || r.target == other)
    }

    /// `Rules::check` for `r`, which is not counted now.
    fn check(&self, r: &Relationship) -> Result<(), Violation> {
        let kind = |id: &str| self.tree.concept(id).ok_or_else(|| Violation::DanglingReference { id: id.to_string() });
        let (source, target) = (kind(&r.source)?, kind(&r.target)?);
        if self.ends_at(&r.source, &r.target) || self.ends_at(&r.target, &r.source) {
            return Err(Violation::OwnEndpoint);
        }
        let id = |g: &Group| self.tree.items[g.example as usize].id().to_string();
        let one_type = |junction: &str| match self.junctions[junction].types.iter().find(|(kind, g)| g.count > 0 && **kind != r.kind) {
            Some((_, other)) => Err(Violation::JunctionMixedTypes { junction: junction.to_string(), other: id(other) }),
            None => Ok(()),
        };
        let through = |junction: &str, beyond: &BTreeMap<&str, Group>, allowed: &dyn Fn(&str) -> bool| match beyond
            .iter()
            .find(|(kind, g)| g.count > 0 && !allowed(kind))
        {
            Some((_, via)) => Err(Violation::JunctionIndirect { junction: junction.to_string(), via: id(via) }),
            None => Ok(()),
        };
        if source == JUNCTION {
            through(&r.source, &self.junctions[r.source.as_str()].sources, &|s| is_allowed(s, target, &r.kind))?;
            one_type(&r.source)?;
        }
        if target == JUNCTION && !structural(source, &r.kind) {
            through(&r.target, &self.junctions[r.target.as_str()].targets, &|t| is_allowed(source, t, &r.kind))?;
            one_type(&r.target)?;
        }
        if is_allowed(source, target, &r.kind) {
            Ok(())
        } else {
            Err(Violation::NotAllowed)
        }
    }
}

/// Relationships that lead from one to the next (as the end of each other) back to themselves.
fn in_circles(tree: &Tree, related: &[(u32, bool)]) -> HashSet<u32> {
    let next = |at: u32| {
        tree.relationship(at).into_iter().flat_map(|r| [&r.source, &r.target]).filter_map(|end| tree.item(end)).filter(|i| tree.relationship(*i).is_some())
    };
    let mut out = HashSet::new();
    // `false`: on the way now, `true`: done.
    let mut met: HashMap<u32, bool> = HashMap::new();
    for (start, _) in related {
        let mut todo = vec![(*start, false)];
        while let Some((at, leaving)) = todo.pop() {
            if leaving {
                met.insert(at, true);
                continue;
            }
            match met.get(&at) {
                Some(true) => continue,
                Some(false) => {
                    out.insert(at);
                    continue;
                }
                None => {}
            }
            met.insert(at, false);
            todo.push((at, true));
            todo.extend(next(at).map(|n| (n, false)));
        }
    }
    out
}

/// Which of the `related` relationships (new, or with other ends) must not stay as they are: those
/// that Archi would refuse, and those that make one refused which was there before. Of two that
/// exclude each other the one that was there, or comes first, stays. What is left out can make
/// another decision wrong (a relationship that keeps its old ends is back at another junction), so the
/// caller asks again until nothing is found.
pub(super) fn invalid(tree: &Tree, related: &[(u32, bool)]) -> Vec<Invalid> {
    let mut rules = Rules { tree, junctions: HashMap::new() };
    let mut out: Vec<Invalid> = Vec::new();
    let mut gone: HashSet<u32> = HashSet::new();
    let mut leave = |at: u32, violation: Violation, gone: &mut HashSet<u32>| {
        if gone.insert(at) {
            out.push(Invalid { relationship: tree.items[at as usize].id().to_string(), violation });
        }
    };
    for at in in_circles(tree, related) {
        leave(at, Violation::OwnEndpoint, &mut gone);
    }
    let relationships = || (0..tree.items.len() as u32).filter_map(|at| tree.relationship(at).map(|r| (at, r)));
    for (at, _) in related {
        let Some(r) = tree.relationship(*at) else { continue };
        for end in [r.source.as_str(), r.target.as_str()] {
            if tree.concept(end) == Some(JUNCTION) {
                rules.junctions.entry(end).or_default();
            }
        }
    }
    let new: HashSet<u32> = related.iter().map(|(at, _)| *at).collect();
    for (at, r) in relationships().filter(|(at, _)| !gone.contains(at)) {
        rules.count(at, r, true);
    }
    for (at, _) in related.iter().rev().filter(|(at, _)| !gone.contains(at)).copied().collect::<Vec<_>>() {
        let Some(r) = tree.relationship(at) else { continue };
        rules.count(at, r, false);
        match rules.check(r) {
            Ok(()) => rules.count(at, r, true),
            Err(violation) => leave(at, violation, &mut gone),
        }
    }
    // What was there before and is refused now: a structural relationship into a junction is not asked
    // itself, and a relationship can get an end that another one starts from.
    let mut wrong: HashMap<(&str, &str), String> = HashMap::new();
    for (_, r) in relationships().filter(|(at, _)| !new.contains(at)) {
        if let Some(j) = rules.junctions.get(r.source.as_str()) {
            let target = rules.kind(&r.target);
            for (source, _) in j.sources.iter().filter(|(source, g)| g.count > 0 && !is_allowed(source, target, &r.kind)) {
                wrong.entry((&r.source, source)).or_insert_with(|| r.common.id.clone());
            }
        }
        for (end, other) in [(&r.source, &r.target), (&r.target, &r.source)] {
            if let Some(at) = tree.item(end).filter(|at| new.contains(at) && rules.ends_at(end, other)) {
                leave(at, Violation::OwnEndpoint, &mut gone);
            }
        }
    }
    for (at, _) in related {
        let Some(r) = tree.relationship(*at) else { continue };
        if let Some(via) = wrong.get(&(r.target.as_str(), rules.kind(&r.source))) {
            leave(*at, Violation::JunctionIndirect { junction: r.target.clone(), via: via.clone() }, &mut gone);
        }
    }
    out
}
