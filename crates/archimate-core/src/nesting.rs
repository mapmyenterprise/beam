//! Connections that start on connections, in one figure's list. Archi's file nests such a connection in the one it
//! starts on; Beam keeps the list flat, in the order of the file. Everything that needs that order takes it from
//! here (reading, writing, editing, the merge), so that a model and its file never disagree.
//!
//! Connections that start on each other in a circle have no place in such a nesting: Archi loses them. Beam makes
//! none (`edit/circles.rs`) but keeps one that is there. One connection of the circle counts as if it started at the
//! figure, the others hang on it as always; each keeps its `source`.

use std::collections::HashMap;

use crate::model::{Connection, DiagramObject, Folder, Item, Model};

/// Positions in `list` in the order of the file, each with how deep it is nested. Every connection comes once.
pub(crate) fn file_order(list: &[Connection]) -> Vec<(usize, usize)> {
    let mut at: HashMap<&str, usize> = HashMap::with_capacity(list.len());
    for (i, c) in list.iter().enumerate() {
        at.entry(&c.common.id).or_insert(i);
    }
    let source: Vec<Option<usize>> = list.iter().map(|c| at.get(c.source.as_str()).copied()).collect();
    let mut starting_on: Vec<Vec<usize>> = vec![Vec::new(); list.len()];
    for (i, s) in source.iter().enumerate() {
        if let Some(s) = s {
            starting_on[*s].push(i);
        }
    }

    let mut order = Vec::with_capacity(list.len());
    let mut done = vec![false; list.len()];
    let mut place = |top: usize, done: &mut Vec<bool>| {
        let mut todo = vec![(top, 0)];
        while let Some((i, depth)) = todo.pop() {
            if !std::mem::replace(&mut done[i], true) {
                order.push((i, depth));
                todo.extend(starting_on[i].iter().rev().map(|c| (*c, depth + 1)));
            }
        }
    };
    for i in (0..list.len()).filter(|i| source[*i].is_none()) {
        place(i, &mut done);
    }
    // The rest hangs on circles: up from the first one left until one comes again, which is in the circle.
    let mut seen = vec![false; list.len()];
    for start in 0..list.len() {
        let mut i = start;
        while !done[i] && !std::mem::replace(&mut seen[i], true) {
            i = source[i].unwrap_or(i);
        }
        place(i, &mut done);
    }
    order
}

/// Bring `list` into the order of the file.
pub(crate) fn sort(list: &mut Vec<Connection>) {
    // Almost always no connection starts on another one: every source is the figure itself.
    let Some(first) = list.first() else { return };
    if list.iter().all(|c| c.source == first.source && c.common.id != first.source) {
        return;
    }
    let order = file_order(list);
    if order.is_sorted_by_key(|(i, _)| *i) {
        return;
    }
    let mut taken: Vec<Option<Connection>> = std::mem::take(list).into_iter().map(Some).collect();
    list.extend(order.into_iter().filter_map(|(i, _)| taken[i].take()));
}

/// [`sort`] for every figure of the model.
pub(crate) fn sort_all(m: &mut Model) {
    fn figures(list: &mut [DiagramObject]) {
        for o in list {
            sort(&mut o.source_connections);
            figures(&mut o.children);
        }
    }
    fn folders(list: &mut [Folder]) {
        for f in list {
            for item in &mut f.items {
                if let Item::Diagram(d) = item {
                    figures(&mut d.children);
                }
            }
            folders(&mut f.folders);
        }
    }
    folders(&mut m.folders);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `"a b>a"`: a from the figure, b from a.
    fn list(text: &str) -> Vec<Connection> {
        let one = |t: &str| {
            let (id, source) = t.split_once('>').unwrap_or((t, "figure"));
            let mut c = Connection { source: source.into(), ..Default::default() };
            c.common.id = id.into();
            c
        };
        text.split(' ').map(one).collect()
    }

    #[track_caller]
    fn check(given: &str, expected: &str) {
        let given = list(given);
        let order: Vec<String> = file_order(&given).into_iter().map(|(i, depth)| format!("{}{depth}", given[i].common.id)).collect();
        assert_eq!(order.join(" "), expected);
        let mut sorted = given;
        sort(&mut sorted);
        let ids: Vec<&str> = sorted.iter().map(|c| c.common.id.as_str()).collect();
        assert_eq!(ids, expected.split(' ').map(|e| &e[..1]).collect::<Vec<_>>());
        // The file read again: nothing moves any more.
        assert!(file_order(&sorted).is_sorted_by_key(|(i, _)| *i), "{ids:?}");
    }

    #[test]
    fn each_behind_the_one_it_starts_on() {
        check("a b c", "a0 b0 c0");
        check("a b c>a d>c e>a", "a0 c1 d2 e1 b0");
        check("d>c c>a a", "a0 c1 d2");
    }

    #[test]
    fn circles_are_there_once_and_whole() {
        check("a>a", "a0");
        check("a>b b>a", "a0 b1");
        check("x a>c b>a c>b", "x0 a0 b1 c2");
        // Hanging on a circle, before and behind it.
        check("z>a a>b b>a y>b", "a0 z1 b1 y2");
        check("a>b b>a c>d d>c", "a0 b1 c0 d1");
    }

    #[test]
    fn a_long_chain_needs_no_deep_recursion() {
        let mut chain = list("c0");
        chain.extend((1..50_000).flat_map(|i| list(&format!("c{i}>c{}", i - 1))));
        chain.reverse();
        assert_eq!(file_order(&chain).last(), Some(&(0, 49_999)));
        chain[49_999].source = "c49999".into();
        assert_eq!(file_order(&chain).len(), 50_000);
    }
}
