//! Undo of a property change in a shared model (bug 143). A property command logs the object's whole
//! list, so setting the old list back would drop what someone else changed meanwhile. Instead the
//! difference between the list before and after the undone change is taken out of the list as it
//! is now.

use crate::model::Property;

/// Lists longer than this are not compared entry by entry (the work grows with the square, and a
/// shared model's server does it too): they are set as a whole.
const MAX_MERGED: usize = 1000;

/// The list `now` without the change that made `after` out of `before`: what the change added goes,
/// what it removed comes back, and the names, values and places it changed are as they were, also
/// over a later change to the same property (as an undo does with every field). Everything else
/// stays as it is now.
pub(super) fn revert_properties(before: &[Property], after: &[Property], now: &[Property]) -> Vec<Property> {
    if now == after || [before, after, now].iter().any(|l| l.len() > MAX_MERGED) {
        return before.to_vec();
    }
    let old = pairs(after, before);
    let current = pairs(after, now);
    // Per property of `now`: what becomes of it, and which one of `before` it is.
    let mut list: Vec<(Option<usize>, Property)> = now.iter().cloned().map(|p| (None, p)).collect();
    let mut gone = vec![false; now.len()];
    // Properties of `before` that need a place: removed by the change, or moved.
    let mut place: Vec<(usize, Property)> = Vec::new();
    let crossings = crossings(&old);
    for (i, a) in after.iter().enumerate() {
        // Someone else removed it: there is nothing to set back.
        let Some(n) = current[i] else { continue };
        let Some(b) = old[i] else {
            gone[n] = true;
            continue;
        };
        let (was, p) = (&before[b], &mut list[n].1);
        if was.key != a.key {
            p.key = was.key.clone();
        }
        if was.value != a.value {
            p.value = was.value.clone();
        }
        if moved(&old, &crossings, i) {
            gone[n] = true;
            place.push((b, p.clone()));
        } else {
            list[n].0 = Some(b);
        }
    }
    place.extend((0..before.len()).filter(|b| !old.contains(&Some(*b))).map(|b| (b, before[b].clone())));
    place.sort_by_key(|(b, _)| *b);
    let mut gone = gone.into_iter();
    list.retain(|_| !gone.next().unwrap_or(false));
    for (b, p) in place {
        // Behind the nearest property that was before it and is still there.
        let at = list.iter().enumerate().filter_map(|(i, (x, _))| x.filter(|x| *x < b).map(|x| (x, i))).max().map_or(0, |(_, i)| i + 1);
        list.insert(at, (Some(b), p));
    }
    list.into_iter().map(|(_, p)| p).collect()
}

/// Which property of `to` each one of `from` is: equal ones in the same order first, then equal ones
/// that moved, then those of the same name (another value), then those of the same value (renamed).
fn pairs(from: &[Property], to: &[Property]) -> Vec<Option<usize>> {
    let mut out = common_order(from, to);
    let mut taken: Vec<bool> = (0..to.len()).map(|j| out.contains(&Some(j))).collect();
    let same: [fn(&Property, &Property) -> bool; 3] = [|a, b| a == b, |a, b| a.key == b.key, |a, b| a.value == b.value];
    for same in same {
        for (i, a) in from.iter().enumerate() {
            if out[i].is_none() {
                if let Some(j) = (0..to.len()).find(|j| !taken[*j] && same(a, &to[*j])) {
                    out[i] = Some(j);
                    taken[j] = true;
                }
            }
        }
    }
    out
}

/// The longest common subsequence of equal properties.
fn common_order(from: &[Property], to: &[Property]) -> Vec<Option<usize>> {
    let width = to.len() + 1;
    let mut longest = vec![0usize; (from.len() + 1) * width];
    for i in (0..from.len()).rev() {
        for j in (0..to.len()).rev() {
            longest[i * width + j] =
                if from[i] == to[j] { longest[(i + 1) * width + j + 1] + 1 } else { longest[(i + 1) * width + j].max(longest[i * width + j + 1]) };
        }
    }
    let mut out = vec![None; from.len()];
    let (mut i, mut j) = (0, 0);
    while i < from.len() && j < to.len() {
        if from[i] == to[j] {
            out[i] = Some(j);
            (i, j) = (i + 1, j + 1);
        } else if longest[(i + 1) * width + j] >= longest[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Is the `i`-th pair out of order with most of the others? Then the change moved that property.
fn moved(pairs: &[Option<usize>], crossings: &[usize], i: usize) -> bool {
    let Some(at) = pairs[i] else { return false };
    let crossed = |k: usize, other: usize| (k < i) != (other < at);
    // Of two that crossed only each other, the first one moved.
    pairs.iter().enumerate().any(|(k, p)| k != i && p.is_some_and(|o| crossed(k, o) && (crossings[i], k) > (crossings[k], i)))
}

/// Per pair, with how many others it is out of order.
fn crossings(pairs: &[Option<usize>]) -> Vec<usize> {
    let count = |i: usize, at: usize| pairs.iter().enumerate().filter(|(k, p)| *k != i && p.is_some_and(|o| (*k < i) != (o < at))).count();
    pairs.iter().enumerate().map(|(i, p)| p.map_or(0, |at| count(i, at))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "a=1 b=2" as a list.
    fn list(text: &str) -> Vec<Property> {
        let some = |s: &str| Some(s.to_string()).filter(|s| !s.is_empty());
        text.split_whitespace().map(|p| p.split_once('=').unwrap()).map(|(k, v)| Property { key: some(k), value: some(v) }).collect()
    }

    #[track_caller]
    fn check(before: &str, after: &str, now: &str, expected: &str) {
        let text = |l: &[Property]| {
            l.iter().map(|p| format!("{}={}", p.key.as_deref().unwrap_or_default(), p.value.as_deref().unwrap_or_default())).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(text(&revert_properties(&list(before), &list(after), &list(now))), expected);
    }

    #[test]
    fn what_someone_else_changed_stays() {
        // My value; theirs is another property's value, a new one, a removed one, a renamed one.
        check("a=1 b=2", "a=9 b=2", "a=9 b=7", "a=1 b=7");
        check("a=1 b=2", "a=9 b=2", "x=0 a=9 b=2 c=3", "x=0 a=1 b=2 c=3");
        check("a=1 b=2", "a=9 b=2", "a=9", "a=1");
        check("a=1 b=2", "a=9 b=2", "a=9 bb=2", "a=1 bb=2");
        // I added one, removed one, renamed one.
        check("a=1", "a=1 n=5", "a=2 n=5 c=3", "a=2 c=3");
        check("a=1 b=2 c=3", "a=1 c=3", "a=1 c=4 d=5", "a=1 b=2 c=4 d=5");
        check("a=1 b=2", "k=1 b=2", "k=1 b=7", "a=1 b=7");
    }

    #[test]
    fn the_same_property_is_set_back_over_a_later_change() {
        check("a=1 b=2", "a=9 b=2", "a=5 b=2", "a=1 b=2");
        // One I added goes even if its value is another now; one that is gone stays gone.
        check("a=1", "a=1 n=5", "a=1 n=6", "a=1");
        check("a=1 b=2", "a=9 b=2", "b=3", "b=3");
        check("", "n=5", "", "");
    }

    #[test]
    fn a_move_is_moved_back() {
        check("a=1 b=2 c=3", "b=2 c=3 a=1", "b=2 c=3 a=1 d=4", "a=1 b=2 c=3 d=4");
        check("a=1 b=2 c=3", "c=3 a=1 b=2", "c=3 a=1 b=7", "a=1 b=7 c=3");
        check("a=1 b=2", "b=2 a=1", "b=2 a=1 c=3", "a=1 b=2 c=3");
    }

    #[test]
    fn a_name_can_appear_several_times() {
        check("t=1 t=2 t=3", "t=1 t=9 t=3", "t=1 t=9 t=3 u=0", "t=1 t=2 t=3 u=0");
        check("t=1 t=1", "t=1 t=1 t=1", "t=1 t=1 t=1 u=0", "t=1 t=1 u=0");
        check("=1 b=2", "=9 b=2", "=9 b=3", "=1 b=3");
    }
}
