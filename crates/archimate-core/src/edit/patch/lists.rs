//! Merging what a patch changes in an object with what others changed in it: lists entry by entry,
//! single values as a whole.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use crate::xml::Node;

use super::*;

/// An entry's name in a list: its key, and the how-many-eth with that key it is.
pub(crate) type Entry<K> = (Rc<K>, usize);

pub(crate) fn entries<'t, T, K: Eq + Hash>(list: &'t [T], key: &impl Fn(&T) -> K) -> Vec<(Entry<K>, &'t T)> {
    let mut count: HashMap<Rc<K>, usize> = HashMap::new();
    let mut out = Vec::with_capacity(list.len());
    for t in list {
        let k = Rc::new(key(t));
        let n = count.entry(k.clone()).or_default();
        out.push(((k, *n), t));
        *n += 1;
    }
    out
}

/// `now` with the change that made `after` out of `before`, entry by entry: what it removed goes, what
/// it changed gets its value, what it added comes behind the entry it stands behind in `after` (or
/// at the end). Everything else stays as it is now.
fn merge_list<T: Clone + PartialEq, K: Eq + Hash>(before: &[T], after: &[T], now: &[T], key: impl Fn(&T) -> K) -> Vec<T> {
    if now == before {
        return after.to_vec();
    }
    let (before, after, now) = (entries(before, &key), entries(after, &key), entries(now, &key));
    let was: HashMap<&Entry<K>, &T> = before.iter().map(|(k, t)| (k, *t)).collect();
    let wanted: HashMap<&Entry<K>, &T> = after.iter().map(|(k, t)| (k, *t)).collect();
    let there: HashSet<&Entry<K>> = now.iter().map(|(k, _)| k).collect();
    let mut behind: HashMap<Option<&Entry<K>>, Vec<T>> = HashMap::new();
    let mut last = None;
    for (k, t) in &after {
        if there.contains(k) {
            last = Some(k);
        } else if !was.contains_key(k) {
            behind.entry(last).or_default().push((*t).clone());
        }
    }
    let mut out = Vec::new();
    for (k, t) in &now {
        match (was.get(k), wanted.get(k)) {
            (Some(_), None) => {}
            (Some(b), Some(a)) if a != b => out.push((*a).clone()),
            (None, Some(a)) => out.push((*a).clone()),
            _ => out.push((*t).clone()),
        }
        out.extend(behind.remove(&Some(k)).unwrap_or_default());
    }
    out.extend(behind.remove(&None).unwrap_or_default());
    out
}

pub(super) fn merge_attrs(before: &[(String, String)], after: &[(String, String)], now: &[(String, String)]) -> Vec<(String, String)> {
    merge_list(before, after, now, |(k, _)| k.clone())
}

/// Kept child nodes: a feature by its name, a specialization by its id, others by their place.
pub(super) fn merge_nodes(before: &[Node], after: &[Node], now: &[Node]) -> Vec<Node> {
    merge_list(before, after, now, |n| {
        let own = match n.name.as_str() {
            "feature" => n.attr("name"),
            "profile" => n.attr("id"),
            _ => None,
        };
        (n.name.clone(), own.map(str::to_string))
    })
}

pub(super) fn merge_properties(before: &[Property], after: &[Property], now: &[Property]) -> Vec<Property> {
    // Taking the change `after` → `before` back is making the change `before` → `after`.
    property_merge::revert_properties(after, before, now)
}

/// The patch's value if it changes it, else the one there is now.
pub(super) fn pick<T: Clone + PartialEq>(before: &T, after: &T, now: &T) -> T {
    if before == after { now } else { after }.clone()
}

fn merge_common(before: &Common, after: &Common, now: &Common) -> Common {
    Common {
        id: after.id.clone(),
        name: pick(&before.name, &after.name, &now.name),
        documentation: pick(&before.documentation, &after.documentation, &now.documentation),
        properties: merge_properties(&before.properties, &after.properties, &now.properties),
        extra_attrs: merge_attrs(&before.extra_attrs, &after.extra_attrs, &now.extra_attrs),
        extra_children: merge_nodes(&before.extra_children, &after.extra_children, &now.extra_children),
    }
}

/// An object the patch takes out (`before`) and puts in again (`after`), with what others changed
/// in it meanwhile (`now`: as it was when the patch took it out).
pub(super) fn merge_insert(before: &Op, mut after: Op, now: &Op) -> Op {
    match (before, &mut after, now) {
        (Op::InsertItem { item: b, .. }, Op::InsertItem { item: a, .. }, Op::InsertItem { item: n, .. }) => match (b, a, n) {
            (Item::Element(b), Item::Element(a), Item::Element(n)) => a.common = merge_common(&b.common, &a.common, &n.common),
            (Item::Relationship(b), Item::Relationship(a), Item::Relationship(n)) => {
                a.common = merge_common(&b.common, &a.common, &n.common);
                a.source = pick(&b.source, &a.source, &n.source);
                a.target = pick(&b.target, &a.target, &n.target);
            }
            _ => {}
        },
        (Op::InsertObject { object: b, .. }, Op::InsertObject { object: a, .. }, Op::InsertObject { object: n, .. }) => {
            a.common = merge_common(&b.common, &a.common, &n.common);
            a.archimate_element = pick(&b.archimate_element, &a.archimate_element, &n.archimate_element);
            a.bounds = pick(&b.bounds, &a.bounds, &n.bounds);
        }
        (Op::InsertConnection { connection: b, .. }, Op::InsertConnection { connection: a, .. }, Op::InsertConnection { connection: n, .. }) => {
            a.common = merge_common(&b.common, &a.common, &n.common);
            a.source = pick(&b.source, &a.source, &n.source);
            a.target = pick(&b.target, &a.target, &n.target);
            a.archimate_relationship = pick(&b.archimate_relationship, &a.archimate_relationship, &n.archimate_relationship);
            a.bendpoints = pick(&b.bendpoints, &a.bendpoints, &n.bendpoints);
            // The connections at it stayed where they are.
            a.target_connections = n.target_connections.clone();
        }
        (Op::InsertFolder { folder: b, .. }, Op::InsertFolder { folder: a, .. }, Op::InsertFolder { folder: n, .. }) => {
            a.common = merge_common(&b.common, &a.common, &n.common);
        }
        _ => {}
    }
    after
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<(String, String)> {
        text.split_whitespace().filter_map(|p| p.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
    }

    #[test]
    fn lists_are_merged_entry_by_entry() {
        let check = |before: &str, after: &str, now: &str, expected: &str| {
            assert_eq!(merge_attrs(&list(before), &list(after), &list(now)), list(expected), "{before} -> {after} on {now}");
        };
        check("a=1 b=2", "b=2 a=3", "a=1 b=2", "b=2 a=3"); // unchanged: exactly the patch's list
        check("a=1 b=2", "a=9 b=2", "a=1 b=7 c=3", "a=9 b=7 c=3");
        check("a=1 b=2", "a=9 b=2", "a=5 b=2", "a=9 b=2"); // the patch's value over a later one
        check("a=1 b=2", "b=2", "a=5 b=2 c=3", "b=2 c=3");
        check("a=1", "a=1 n=5", "a=2 c=3", "a=2 n=5 c=3");
        check("", "n=5", "n=6", "n=5"); // added by both
        check("a=1 b=2", "a=9 b=2", "b=2", "b=2"); // removed by someone else: stays removed
        check("a=1", "n=5", "c=3", "c=3 n=5");
    }
}
