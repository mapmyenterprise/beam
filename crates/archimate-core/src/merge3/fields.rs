//! The data of the merged objects, field by field and entry by entry, the order of their lists, and the
//! model put together from them.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::compare::{specialization, ComparedField, ComparedKind, Thing};
use crate::edit::{connection_shell, entries, folder_shell, item_shell, object_shell, without_missing, Entry};
use crate::ids::{self, Keep};
use crate::importer::item_common_mut;
use crate::model::*;
use crate::xml::{self, Node as Xml};

use super::nodes::{same_data, Engine, Links, Work, BASE, OURS, ROOT, THEIRS};
use super::{MergeChoice, MergeConflictKind, MergeValue};

/// Names listed for an order.
const ORDER_NAMES: usize = 30;

/// An object without what is in it.
enum Shell {
    Folder(Folder),
    Item(Item),
    Figure(DiagramObject),
    Connection(Connection),
}

impl Shell {
    fn of(thing: Thing) -> Option<Shell> {
        Some(match thing {
            Thing::Model(_) => return None,
            Thing::Folder(f) => Shell::Folder(folder_shell(f)),
            Thing::Item(i) => Shell::Item(item_shell(i)),
            Thing::Figure(o) => Shell::Figure(object_shell(o)),
            Thing::Connection(c) => Shell::Connection(connection_shell(c)),
        })
    }

    fn common_mut(&mut self) -> Option<&mut Common> {
        match self {
            Shell::Folder(f) => Some(&mut f.common),
            Shell::Item(i) => item_common_mut(i),
            Shell::Figure(o) => Some(&mut o.common),
            Shell::Connection(c) => Some(&mut c.common),
        }
    }
}

/// The value one side changed and the other did not; `None`: both did, differently.
fn unless_both<T: PartialEq>(base: Option<T>, ours: T, theirs: T) -> Option<T> {
    if ours == theirs || base.as_ref() == Some(&theirs) {
        Some(ours)
    } else if base.as_ref() == Some(&ours) {
        Some(theirs)
    } else {
        None
    }
}

fn text(text: Option<&str>) -> MergeValue {
    MergeValue { text: text.map(str::to_string), id: None }
}

/// The order of the merged list with the entries `keep` says, all of which are in `ours` or `theirs`.
///
/// What both have stands in the order of the side that changed it; if both did, `both_changed` says which
/// one counts. What only one has comes behind what it stands behind there. Two such runs at one place
/// come in the order of their first entries (`by`): the same whichever side is ours.
fn merge_order<K: Clone + Eq + Hash>(
    [base, ours, theirs]: [&[K]; 3],
    keep: impl Fn(&K) -> bool,
    by: impl Fn(&K, &K) -> Ordering,
    both_changed: impl FnOnce() -> usize,
) -> Vec<K> {
    let set = |list: &[K]| list.iter().filter(|k| keep(k)).cloned().collect::<HashSet<K>>();
    let (in_ours, in_theirs, in_base) = (set(ours), set(theirs), set(base));
    let common = |list: &[K]| list.iter().filter(|k| in_ours.contains(k) && in_theirs.contains(k)).cloned().collect::<Vec<K>>();
    let (from_ours, from_theirs) = (common(ours), common(theirs));
    let order = if from_ours == from_theirs {
        from_ours
    } else {
        let old = |list: &[K]| list.iter().filter(|k| in_base.contains(k)).cloned().collect::<Vec<K>>();
        let (before, a, b) = (common(base), old(&from_ours), old(&from_theirs));
        let first = match (a == before, b == before) {
            (true, false) => THEIRS,
            (false, true) => OURS,
            (false, false) if a != b => both_changed(),
            // Only in what both added.
            _ => {
                let differs = from_ours.iter().zip(&from_theirs).map(|(x, y)| by(x, y)).find(|o| o.is_ne());
                if differs == Some(Ordering::Greater) {
                    THEIRS
                } else {
                    OURS
                }
            }
        };
        if first == THEIRS {
            from_theirs
        } else {
            from_ours
        }
    };
    let common: HashSet<&K> = order.iter().collect();
    let mut runs: [HashMap<Option<&K>, Vec<&K>>; 2] = Default::default();
    for (list, runs) in [ours, theirs].into_iter().zip(&mut runs) {
        let mut last = None;
        for k in list {
            if common.contains(k) {
                last = Some(k);
            } else if keep(k) {
                runs.entry(last).or_default().push(k);
            }
        }
    }
    let mut out = Vec::with_capacity(order.len());
    for place in std::iter::once(None).chain(order.iter().map(Some)) {
        out.extend(place.cloned());
        let [mine, other] = [&runs[0], &runs[1]].map(|runs| runs.get(&place).map(Vec::as_slice).unwrap_or_default());
        let theirs_first = matches!((mine.first(), other.first()), (Some(a), Some(b)) if by(a, b).is_gt());
        let (first, second) = if theirs_first { (other, mine) } else { (mine, other) };
        out.extend(first.iter().chain(second).map(|k| (*k).clone()));
    }
    out
}

/// How a list of an object is merged entry by entry.
struct List<T: 'static> {
    /// Its name in a conflict about its order.
    name: &'static str,
    key: fn(&T) -> String,
    /// What a conflict about an entry is called; `None`: not a question of its own, take ours.
    #[allow(clippy::type_complexity)]
    field: fn(&T) -> Option<(ComparedField, Option<String>)>,
    value: fn(&T) -> String,
}

const PROPERTIES: List<Property> = List {
    name: "properties",
    key: |p| p.key.clone().unwrap_or_default(),
    field: |p| Some((ComparedField::Property, Some(p.key.clone().unwrap_or_default()))),
    value: |p| p.value.clone().unwrap_or_default(),
};

const ATTRIBUTES: List<(String, String)> = List {
    name: "attributes",
    key: |(k, _)| k.clone(),
    field: |(k, _)| match k.as_str() {
        "profiles" => Some((ComparedField::Specialization, None)),
        _ => Some((ComparedField::Attribute, Some(k.clone()))),
    },
    value: |(_, v)| v.clone(),
};

/// As [`ATTRIBUTES`], for a figure: the view it refers to is one of its links.
const FIGURE_ATTRIBUTES: List<(String, String)> =
    List { field: |(k, v)| if k == "model" { None } else { (ATTRIBUTES.field)(&(k.clone(), v.clone())) }, ..ATTRIBUTES };

const CHILDREN: List<Xml> = List {
    name: "kept",
    key: |n| {
        let own = match n.name.as_str() {
            "feature" => n.attr("name"),
            "profile" => n.attr("id"),
            _ => None,
        };
        format!("{}\n{}", n.name, own.unwrap_or_default())
    },
    field: |n| {
        Some(match n.name.as_str() {
            "content" => (ComparedField::Text, None),
            "feature" => (ComparedField::Feature, n.attr("name").map(str::to_string)),
            "profile" => (ComparedField::Specialization, n.attr("id").map(str::to_string)),
            name => (ComparedField::Other, Some(name.to_string())),
        })
    },
    value: |n| match n.name.as_str() {
        "content" => n.text.clone(),
        "feature" => n.attr("value").unwrap_or_default().to_string(),
        "profile" => specialization(n),
        _ => xml::fragment(n),
    },
};

fn profiles(m: &Model) -> impl Iterator<Item = (&str, &Xml)> {
    m.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| Some((n.attr("id")?, n)))
}

fn profiles_of(c: Option<&Common>) -> impl Iterator<Item = &str> {
    c.and_then(|c| c.extra_attrs.iter().find(|(k, _)| k == "profiles")).into_iter().flat_map(|(_, v)| v.split_whitespace())
}

impl<'m> Engine<'m> {
    /// A conflict about a field of `n` with three texts. A value counts more than none, else ours.
    fn ask(&mut self, n: u32, kind: MergeConflictKind, field: ComparedField, key: Option<&str>, values: [MergeValue; 3]) -> usize {
        let mut c = self.conflict(kind, n, Some(field), key);
        [c.base, c.ours, c.theirs] = values;
        if c.ours.text.is_none() && c.theirs.text.is_some() {
            c.default = MergeChoice::Theirs;
        }
        self.decide(Some(n), c).side()
    }

    /// A single value.
    fn field<T: PartialEq + Clone>(&mut self, n: u32, field: ComparedField, [b, o, t]: [Option<&T>; 3], show: impl Fn(&T) -> Option<String>) -> Option<T> {
        let (Some(o), Some(t)) = (o, t) else { return o.or(t).cloned() };
        if let Some(value) = unless_both(b, o, t) {
            return Some(value.clone());
        }
        let value = |v: Option<&T>| MergeValue { text: v.and_then(&show), id: None };
        let side = self.ask(n, MergeConflictKind::UpdateUpdate, field, None, [value(b), value(Some(o)), value(Some(t))]);
        Some(if side == THEIRS { t } else { o }.clone())
    }

    fn list<T: Clone + PartialEq>(&mut self, n: u32, [b, o, t]: [&[T]; 3], of: &List<T>) -> Vec<T> {
        if o == t || b == t {
            return o.to_vec();
        }
        if b == o {
            return t.to_vec();
        }
        let lists = [b, o, t].map(|list| entries(list, &of.key));
        let maps = [0, 1, 2].map(|side| lists[side].iter().map(|(k, v)| (k, *v)).collect::<HashMap<&Entry<String>, &T>>());
        let mut kept: HashMap<&Entry<String>, &T> = HashMap::new();
        for (k, _) in lists[OURS].iter().chain(lists[THEIRS].iter().filter(|(k, _)| !maps[OURS].contains_key(k))) {
            let [bv, ov, tv] = [0, 1, 2].map(|side| maps[side].get(k).copied());
            let value = unless_both(Some(bv), ov, tv).unwrap_or_else(|| {
                let Some((field, key)) = ov.or(tv).and_then(of.field) else { return ov.or(tv) };
                // The second of several with one key.
                let key = if k.1 > 0 { Some(format!("{}#{}", key.unwrap_or_default(), k.1 + 1)) } else { key };
                let deleted = bv.is_some() && (ov.is_none() || tv.is_none());
                let kind = if deleted { MergeConflictKind::DeleteUpdate } else { MergeConflictKind::UpdateUpdate };
                let values = [(BASE, bv), (OURS, ov), (THEIRS, tv)].map(|(side, v)| {
                    let text = v.map(of.value);
                    match field {
                        ComparedField::Specialization if n != ROOT => {
                            MergeValue { text: text.as_deref().map(|ids| self.sides[side].specializations(ids)), id: text }
                        }
                        _ => MergeValue { text, id: None },
                    }
                });
                if self.ask(n, kind, field, key.as_deref(), values) == THEIRS {
                    tv
                } else {
                    ov
                }
            });
            if let Some(value) = value {
                kept.insert(k, value);
            }
        }
        let keys = [0, 1, 2].map(|side| lists[side].iter().map(|(k, _)| k).collect::<Vec<_>>());
        let names = |side: usize| Some(keys[side].iter().take(ORDER_NAMES).map(|k| k.0.replace('\n', " ")).collect::<Vec<_>>().join(", "));
        let order = merge_order(
            [&keys[0], &keys[1], &keys[2]],
            |k| kept.contains_key(k),
            |a, b| a.cmp(b),
            || self.ask(n, MergeConflictKind::Order, ComparedField::Order, Some(of.name), [0, 1, 2].map(|side| text(names(side).as_deref()))),
        );
        order.into_iter().filter_map(|k| kept.get(k).map(|v| (*v).clone())).collect()
    }

    fn common(&mut self, n: u32, c: [Option<&Common>; 3]) -> Common {
        let [b, Some(o), Some(t)] = c else { return c[OURS].or(c[THEIRS]).cloned().unwrap_or_default() };
        let empty = Common::default();
        let lists = b.unwrap_or(&empty);
        let plain = |v: &Option<String>| v.clone();
        let attributes = if self.nodes[n as usize].sort == ComparedKind::Figure { FIGURE_ATTRIBUTES } else { ATTRIBUTES };
        Common {
            id: o.id.clone(),
            name: self.field(n, ComparedField::Name, c.map(|c| c.map(|c| &c.name)), plain).flatten(),
            documentation: self.field(n, ComparedField::Documentation, c.map(|c| c.map(|c| &c.documentation)), plain).flatten(),
            properties: self.list(n, [&lists.properties, &o.properties, &t.properties], &PROPERTIES),
            extra_attrs: self.list(n, [&lists.extra_attrs, &o.extra_attrs, &t.extra_attrs], &attributes),
            extra_children: self.list(n, [&lists.extra_children, &o.extra_children, &t.extra_children], &CHILDREN),
        }
    }

    fn kind(&mut self, n: u32, kinds: [Option<&String>; 3]) -> String {
        let merged = self.field(n, ComparedField::Type, kinds, |k| Some(k.clone()));
        let forced = self.forced_kind(n).and_then(|side| kinds[side].cloned());
        forced.or(merged).unwrap_or_default()
    }

    fn bounds(&mut self, n: u32, [b, o, t]: [Option<Bounds>; 3], in_base: bool) -> Option<Bounds> {
        let place = |b: Bounds| (b.x, b.y);
        let size = |b: Bounds| (b.width, b.height);
        let show = |(a, b): &(i32, i32)| Some(format!("{a}, {b}"));
        match (o, t) {
            (Some(o), Some(t)) if b.is_some() || !in_base => {
                let (x, y) = self.field(n, ComparedField::Position, [b.map(place).as_ref(), Some(&place(o)), Some(&place(t))], show)?;
                let (width, height) = self.field(n, ComparedField::Size, [b.map(size).as_ref(), Some(&size(o)), Some(&size(t))], show)?;
                Some(Bounds { x, y, width, height })
            }
            _ => {
                let show = |b: &Option<Bounds>| b.map(|b| format!("{}, {}, {} × {}", b.x, b.y, b.width, b.height));
                self.field(n, ComparedField::Position, [in_base.then_some(&b), Some(&o), Some(&t)], show).flatten()
            }
        }
    }

    /// The object without its contents, and with the merged links.
    fn shell(&mut self, n: u32, l: &Links<'m>) -> Option<Shell> {
        let [b, o, t] = [BASE, OURS, THEIRS].map(|side| self.thing(side, n));
        let mut shell = match (o, t) {
            (Some(o), Some(t)) => {
                if same_data(o, t) || b.is_some_and(|b| same_data(b, t)) {
                    Shell::of(o)
                } else if b.is_some_and(|b| same_data(b, o)) {
                    Shell::of(t)
                } else {
                    self.merge_data(n, b, o, t)
                }
            }
            _ => Shell::of(o.or(t).or(b)?),
        }?;
        let id = |id: Option<&str>| id.unwrap_or_default().to_string();
        let kind = self.forced_kind(n).and_then(|side| self.thing(side, n)?.kind()).map(str::to_string);
        match &mut shell {
            Shell::Item(Item::Element(e)) => e.kind = kind.unwrap_or(std::mem::take(&mut e.kind)),
            Shell::Item(Item::Relationship(r)) => {
                r.kind = kind.unwrap_or(std::mem::take(&mut r.kind));
                (r.source, r.target) = (id(l.source), id(l.target));
            }
            Shell::Figure(o) if o.archimate_element.is_some() => o.archimate_element = l.shows.map(str::to_string),
            Shell::Figure(o) if o.kind == "DiagramModelReference" => {
                if let (Some((_, v)), Some(view)) = (o.common.extra_attrs.iter_mut().find(|(k, _)| k == "model"), l.shows) {
                    *v = view.to_string();
                }
            }
            Shell::Connection(c) => {
                (c.source, c.target) = (id(l.source), id(l.target));
                c.archimate_relationship = l.shows.map(str::to_string);
            }
            _ => {}
        }
        Some(shell)
    }

    /// Both sides changed it.
    fn merge_data(&mut self, n: u32, b: Option<Thing<'m>>, o: Thing<'m>, t: Thing<'m>) -> Option<Shell> {
        let things = [b, Some(o), Some(t)];
        let mut shell = Shell::of(o)?;
        let common = self.common(n, things.map(|t| t.and_then(Thing::common)));
        if let Some(c) = shell.common_mut() {
            *c = common;
        }
        match &mut shell {
            Shell::Folder(f) => {
                let kinds = things.map(|t| if let Some(Thing::Folder(f)) = t { Some(&f.kind) } else { None });
                f.kind = self.field(n, ComparedField::Type, kinds, Clone::clone).flatten();
            }
            Shell::Item(Item::Element(e)) => {
                e.kind = self.kind(n, things.map(|t| if let Some(Thing::Item(Item::Element(e))) = t { Some(&e.kind) } else { None }));
            }
            Shell::Item(Item::Relationship(r)) => {
                r.kind = self.kind(n, things.map(|t| if let Some(Thing::Item(Item::Relationship(r))) = t { Some(&r.kind) } else { None }));
            }
            Shell::Item(Item::Diagram(d)) => {
                let viewpoints = things.map(|t| if let Some(Thing::Item(Item::Diagram(d))) = t { Some(&d.viewpoint) } else { None });
                d.viewpoint = self.field(n, ComparedField::Viewpoint, viewpoints, Clone::clone).flatten();
            }
            Shell::Item(Item::Other(kept)) => {
                let nodes = things.map(|t| if let Some(Thing::Item(Item::Other(n))) = t { Some(n) } else { None });
                *kept = self.field(n, ComparedField::Other, nodes, |n| Some(xml::fragment(n)))?;
            }
            Shell::Figure(f) => {
                let bounds = things.map(|t| if let Some(Thing::Figure(o)) = t { o.bounds } else { None });
                f.bounds = self.bounds(n, bounds, b.is_some());
            }
            Shell::Connection(c) => {
                let points = things.map(|t| if let Some(Thing::Connection(c)) = t { Some(&c.bendpoints) } else { None });
                let show = |list: &Vec<Bendpoint>| {
                    let one = |b: &Bendpoint| format!("{}, {} | {}, {}", b.start_x, b.start_y, b.end_x, b.end_y);
                    (!list.is_empty()).then(|| list.iter().map(one).collect::<Vec<_>>().join("\n"))
                };
                c.bendpoints = self.field(n, ComparedField::Bendpoints, points, show).unwrap_or_default();
            }
        }
        Some(shell)
    }

    // ───────────────────────── the model itself ─────────────────────────

    fn model_shell(&mut self, w: &Work<'m>) -> Model {
        let models = [BASE, OURS, THEIRS].map(|side| Some(self.model(side)));
        let [base, ours, theirs] = [BASE, OURS, THEIRS].map(|side| self.model(side));
        let mut common = self.common(ROOT, models.map(|m| m.map(|m| &m.common)));
        // The declaration of a prefix stays while anything could use it.
        for (k, v) in ours.common.extra_attrs.iter().chain(&theirs.common.extra_attrs).filter(|(k, _)| k.starts_with("xmlns")) {
            if !common.extra_attrs.iter().any(|(there, _)| there == k) {
                common.extra_attrs.push((k.clone(), v.clone()));
            }
        }
        self.keep_used_specializations(w, &mut common);
        Model {
            common,
            version: self.field(ROOT, ComparedField::Version, models.map(|m| m.map(|m| &m.version)), Clone::clone).flatten(),
            purpose: self.field(ROOT, ComparedField::Purpose, models.map(|m| m.map(|m| &m.purpose)), Clone::clone).flatten(),
            images: self.images(base, ours, theirs),
            ..Model::default()
        }
    }

    /// A specialization that one side deleted and the other gave to a concept.
    fn keep_used_specializations(&mut self, w: &Work<'m>, common: &mut Common) {
        for (kept, by) in [(OURS, THEIRS), (THEIRS, OURS)] {
            let there: HashSet<&str> = profiles(self.model(by)).map(|(id, _)| id).collect();
            let old: HashSet<&str> = profiles(self.model(BASE)).map(|(id, _)| id).collect();
            let deleted: Vec<(&str, &Xml)> = profiles(self.model(kept)).filter(|(id, _)| old.contains(id) && !there.contains(id)).collect();
            if deleted.is_empty() {
                continue;
            }
            let mut uses: HashMap<&str, Vec<u32>> = deleted.iter().map(|(id, _)| (*id, Vec::new())).collect();
            for n in (1..self.nodes.len() as u32).filter(|n| w.alive[*n as usize]) {
                let common = |side| self.thing(side, n).and_then(Thing::common);
                for p in profiles_of(common(kept)) {
                    if let Some(uses) = uses.get_mut(p).filter(|_| !profiles_of(common(BASE)).any(|b| b == p)) {
                        uses.push(n);
                    }
                }
            }
            for (id, node) in deleted {
                // Changed there too: that conflict decided already.
                let is_there = common.extra_children.iter().any(|n| n.name == "profile" && n.attr("id") == Some(id));
                if uses[id].is_empty() || is_there {
                    continue;
                }
                let mut c = self.conflict(MergeConflictKind::DeleteUse, ROOT, Some(ComparedField::Specialization), Some(id));
                let value = MergeValue { text: Some(specialization(node)), id: Some(id.to_string()) };
                *(if kept == OURS { &mut c.ours } else { &mut c.theirs }) = value.clone();
                c.base = value;
                self.name_about(&mut c, &uses[id]);
                c.default = MergeChoice::of(kept);
                if self.decide(None, c).side() == kept {
                    common.extra_children.push(node.clone());
                }
            }
        }
    }

    fn images(&mut self, base: &Model, ours: &Model, theirs: &Model) -> std::collections::BTreeMap<String, Vec<u8>> {
        let mut images = std::collections::BTreeMap::new();
        for path in ours.images.keys().chain(theirs.images.keys().filter(|p| !ours.images.contains_key(*p))) {
            let [b, o, t] = [base, ours, theirs].map(|m| m.images.get(path));
            let image = unless_both(Some(b), o, t).unwrap_or_else(|| {
                let size = |i: Option<&Vec<u8>>| text(i.map(|i| format!("{} bytes", i.len())).as_deref());
                let side = self.ask(ROOT, MergeConflictKind::UpdateUpdate, ComparedField::Image, Some(path), [size(b), size(o), size(t)]);
                if side == THEIRS {
                    t
                } else {
                    o
                }
            });
            if let Some(image) = image {
                images.insert(path.clone(), image.clone());
            }
        }
        images
    }

    /// An image that one side took out is still there if the merged model shows it.
    fn keep_used_images(&self, model: &mut Model) {
        let ours_and_theirs = [self.model(OURS), self.model(THEIRS)];
        let missing: HashSet<&String> = ours_and_theirs.iter().flat_map(|m| m.images.keys()).filter(|p| !model.images.contains_key(*p)).collect();
        if missing.is_empty() {
            return;
        }
        for path in crate::archive::referenced_images(&crate::io::to_archimate_xml(model)) {
            if missing.contains(&path) {
                let image = ours_and_theirs.iter().find_map(|m| m.images.get(&path)).cloned().unwrap_or_default();
                model.images.insert(path, image);
            }
        }
    }

    // ───────────────────────── putting it together ─────────────────────────

    /// The order of what is in a list of `n`: `members`, of which each side has some in `lists`.
    fn order(&mut self, n: u32, name: &'static str, lists: [&[u32]; 3], members: &[u32]) -> Vec<u32> {
        let [base, ours, theirs] = lists;
        let mut is_member: HashSet<u32> = HashSet::new();
        // One side changed nothing here, and all of the other's list is in it: as it is.
        for (unchanged, list) in [(theirs == base || ours == theirs, ours), (ours == base, theirs)] {
            if unchanged && list.len() == members.len() {
                if is_member.is_empty() {
                    is_member.extend(members);
                }
                if list.iter().all(|m| is_member.contains(m)) {
                    return list.to_vec();
                }
            }
        }
        is_member.extend(members);
        let this = std::cell::RefCell::new(&mut *self);
        let mut out = merge_order(
            lists,
            |k| is_member.contains(k),
            |a, b| {
                let nodes = &this.borrow().nodes;
                nodes[*a as usize].id.cmp(nodes[*b as usize].id)
            },
            || {
                let this = &mut **this.borrow_mut();
                let names = |side: usize| {
                    let one = |k: &u32| this.sides[side].named(this.nodes[*k as usize].id);
                    text(Some(&lists[side].iter().take(ORDER_NAMES).map(one).collect::<Vec<_>>().join(", ")))
                };
                let values = [0, 1, 2].map(names);
                this.ask(n, MergeConflictKind::Order, ComparedField::Order, Some(name), values)
            },
        );
        if out.len() < members.len() {
            // Moved here by a decision, from a place neither side has it in.
            let listed: HashSet<u32> = out.iter().copied().collect();
            let mut rest: Vec<u32> = members.iter().copied().filter(|m| !listed.contains(m)).collect();
            rest.sort_unstable_by_key(|m| self.nodes[*m as usize].id);
            out.append(&mut rest);
        }
        out
    }

    /// The folder for an element with this type. The type of one side and the folder of the other may not
    /// go together, and Archi does not save a model with a business element among the goals (`ModelChecker`).
    fn folder_for(&self, w: &Work<'m>, n: u32, kind: &str) -> u32 {
        let now = w.links[n as usize].container;
        let Some(wanted) = crate::catalog::element_type(kind).map(|t| t.folder) else { return now };
        let fits = |folder: u32| {
            let mut top = folder;
            while w.alive[top as usize] && w.links[top as usize].container != ROOT {
                top = w.links[top as usize].container;
            }
            w.alive[top as usize] && self.folder_kind(top) == Some(wanted)
        };
        let sides = [OURS, THEIRS].into_iter().filter(|side| self.thing(*side, n).is_some()).map(|side| self.links(side, n).container);
        let tops = self.kids[OURS][ROOT as usize][0].iter().chain(&self.kids[THEIRS][ROOT as usize][0]).copied();
        std::iter::once(now).chain(sides).chain(tops).find(|folder| fits(*folder)).unwrap_or(now)
    }

    /// A specialization is one of a type: the type of one side and the specialization of the other may not go
    /// together. Archi does not save such a concept; it loses the specialization, and that is told.
    fn fit_specialization(&mut self, n: u32, shell: &mut Shell, types: &HashMap<String, String>, kept: &HashSet<String>) {
        let (kind, common) = match shell {
            Shell::Item(Item::Element(e)) => (&e.kind, &mut e.common),
            Shell::Item(Item::Relationship(r)) => (&r.kind, &mut r.common),
            _ => return,
        };
        let is_wrong = |p: &str, of: &str, types: &dyn Fn(&str) -> Option<String>| types(p).is_some_and(|t| t != of);
        let wrong: HashSet<&str> = profiles_of(Some(common)).filter(|p| is_wrong(p, kind, &|p| types.get(p).cloned())).collect();
        if wrong.is_empty() {
            return;
        }
        // So on a side already: not the merge's doing.
        let known = [OURS, THEIRS].into_iter().any(|side| {
            let Some(thing) = self.thing(side, n) else { return false };
            let type_of = |id: &str| profiles(self.model(side)).find(|(p, _)| *p == id).and_then(|(_, p)| p.attr("conceptType").map(str::to_string));
            profiles_of(thing.common()).any(|p| wrong.contains(p) && is_wrong(p, thing.kind().unwrap_or_default(), &type_of))
        });
        if known {
            return;
        }
        let fitting: HashSet<String> = kept.iter().filter(|p| !wrong.contains(p.as_str())).cloned().collect();
        drop(wrong);
        let Some(attrs) = without_missing(common, &fitting) else { return };
        common.extra_attrs = attrs;
        let mut c = self.conflict(MergeConflictKind::LeftOut, n, Some(ComparedField::Specialization), None);
        let value = |side: usize| {
            let ids = profiles_of(self.thing(side, n).and_then(Thing::common)).collect::<Vec<_>>().join(" ");
            MergeValue { text: Some(self.sides[side].specializations(&ids)).filter(|t| !t.is_empty()), id: Some(ids).filter(|t| !t.is_empty()) }
        };
        (c.base, c.ours, c.theirs) = (value(BASE), value(OURS), value(THEIRS));
        self.decide(Some(n), c);
    }

    fn folder_kind(&self, n: u32) -> Option<&'m str> {
        [OURS, THEIRS, BASE].into_iter().find_map(|side| self.thing(side, n)?.kind())
    }

    /// Connections of a figure in the order of the file: each with those that start at it right behind it.
    fn behind_their_sources(&self, w: &Work<'m>, list: Vec<u32>) -> Vec<u32> {
        let here: HashSet<u32> = list.iter().copied().collect();
        let mut starting: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut todo = Vec::new();
        for &c in list.iter().rev() {
            match w.links[c as usize].source.map(|id| self.node(id)).filter(|source| here.contains(source)) {
                Some(source) => starting.entry(source).or_default().push(c),
                None => todo.push(c),
            }
        }
        let mut out = Vec::with_capacity(list.len());
        while let Some(c) = todo.pop() {
            out.push(c);
            todo.extend(starting.remove(&c).unwrap_or_default());
        }
        if out.len() < list.len() {
            // In a circle, in a damaged file.
            let placed: HashSet<u32> = out.iter().copied().collect();
            out.extend(list.into_iter().filter(|c| !placed.contains(c)));
        }
        out
    }

    pub fn build(&mut self, w: &mut Work<'m>) -> Model {
        let mut model = self.model_shell(w);
        let kept: HashSet<String> = profiles(&model).map(|(id, _)| id.to_string()).collect();
        let lost = [BASE, OURS, THEIRS].into_iter().flat_map(|side| profiles(self.model(side))).any(|(id, _)| !kept.contains(id));
        let types: HashMap<String, String> = profiles(&model).filter_map(|(id, p)| Some((id.to_string(), p.attr("conceptType")?.to_string()))).collect();
        let size = self.nodes.len();
        let mut shells: Vec<Option<Shell>> = Vec::with_capacity(size);
        let mut members = vec![<[Vec<u32>; 2]>::default(); size];
        let mut incoming: Vec<Vec<u32>> = vec![Vec::new(); size];
        for n in 0..size as u32 {
            let i = n as usize;
            let mut shell = if n != ROOT && w.alive[i] { self.shell(n, &w.links[i]) } else { None };
            // A specialization that is gone comes off.
            if let Some(c) = shell.as_mut().filter(|_| lost).and_then(Shell::common_mut) {
                if let Some(attrs) = without_missing(c, &kept) {
                    c.extra_attrs = attrs;
                }
            }
            if let Some(shell) = &mut shell {
                self.fit_specialization(n, shell, &types, &kept);
            }
            if let Some(Shell::Item(Item::Element(e))) = &shell {
                if self.links(OURS, n).container != self.links(THEIRS, n).container {
                    w.links[i].container = self.folder_for(w, n, &e.kind);
                }
            }
            if let Some(shell) = &shell {
                let (list, container) = match shell {
                    Shell::Folder(_) | Shell::Figure(_) => (0, w.links[i].container),
                    Shell::Item(_) => (1, w.links[i].container),
                    Shell::Connection(_) => (1, w.owner[i]),
                };
                members[container as usize][list].push(n);
                if let Some(target) = w.links[i].target.filter(|_| matches!(shell, Shell::Connection(_))).map(|id| self.node(id)) {
                    incoming[target as usize].push(n);
                }
            }
            shells.push(shell);
        }
        let mut lists: Vec<[Vec<u32>; 2]> = Vec::with_capacity(size);
        let kids = std::mem::take(&mut self.kids);
        for n in 0..size as u32 {
            let i = n as usize;
            let is_there = n == ROOT || shells[i].is_some();
            let sort = self.nodes[i].sort;
            let lists_of = |list: usize| [0, 1, 2].map(|side: usize| kids[side][i][list].as_slice());
            let mut ordered = |list: usize, name: &'static str| {
                if is_there {
                    self.order(n, name, lists_of(list), &members[i][list])
                } else {
                    Vec::new()
                }
            };
            let first = ordered(0, if sort == ComparedKind::Folder || n == ROOT { "folders" } else { "figures" });
            let mut second = ordered(1, if sort == ComparedKind::Folder { "contents" } else { "connections" });
            if sort == ComparedKind::Figure && second.iter().any(|c| w.links[*c as usize].source != Some(self.nodes[i].id)) {
                second = self.behind_their_sources(w, second);
            }
            lists.push([first, second]);
            if !incoming[i].is_empty() {
                let targets = [BASE, OURS, THEIRS].map(|side| {
                    let ids: &[String] = match self.thing(side, n) {
                        Some(Thing::Figure(o)) => &o.target_connections,
                        Some(Thing::Connection(c)) => &c.target_connections,
                        _ => &[],
                    };
                    ids.iter().filter_map(|id| self.at.get(id.as_str()).copied()).collect::<Vec<_>>()
                });
                let order = self.order(n, "incoming", [&targets[0], &targets[1], &targets[2]], &incoming[i]);
                let ids = order.into_iter().map(|c| self.nodes[c as usize].id.to_string()).collect();
                match &mut shells[i] {
                    Some(Shell::Figure(o)) => o.target_connections = ids,
                    Some(Shell::Connection(c)) => c.target_connections = ids,
                    _ => {}
                }
            }
        }
        self.kids = kids;
        model.folders = folders(&mut shells, &lists, ROOT);
        // Unique among the objects of all three, but a specialization can have the id of an object.
        ids::repair(&mut model, Keep::First);
        self.keep_used_images(&mut model);
        model
    }
}

fn folders(shells: &mut [Option<Shell>], lists: &[[Vec<u32>; 2]], of: u32) -> Vec<Folder> {
    let mut out = Vec::with_capacity(lists[of as usize][0].len());
    for &n in &lists[of as usize][0] {
        if let Some(Shell::Folder(mut f)) = shells[n as usize].take() {
            f.folders = folders(shells, lists, n);
            for &i in &lists[n as usize][1] {
                if let Some(Shell::Item(mut item)) = shells[i as usize].take() {
                    if let Item::Diagram(d) = &mut item {
                        d.children = figures(shells, lists, i);
                    }
                    f.items.push(item);
                }
            }
            out.push(f);
        }
    }
    out
}

fn figures(shells: &mut [Option<Shell>], lists: &[[Vec<u32>; 2]], of: u32) -> Vec<DiagramObject> {
    let mut out = Vec::with_capacity(lists[of as usize][0].len());
    for &n in &lists[of as usize][0] {
        if let Some(Shell::Figure(mut o)) = shells[n as usize].take() {
            o.children = figures(shells, lists, n);
            for &c in &lists[n as usize][1] {
                if let Some(Shell::Connection(c)) = shells[c as usize].take() {
                    o.source_connections.push(c);
                }
            }
            out.push(o);
        }
    }
    out
}
