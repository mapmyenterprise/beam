//! Which objects the merged model has, what they refer to and where they are. An [`Engine`] holds the three
//! models as lists; a round ([`Work`]) goes from what each side did to objects that fit together:
//!
//! 1. what is there: deletions, with what the other side changed in or needs from the deleted;
//! 2. references and places, each taken from the side that changed it;
//! 3. what needs something that is gone goes, or refers to what it did on the other side;
//! 4. a folder that is needed comes back; no folder and no figure is in itself;
//! 5. connections stay within a view and with the ends of what they show.
//!
//! What does not fit is forced to one side ([`Forced`]) in another round.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::compare::{ComparedField, ComparedKind, Entry, Side, Thing};
use crate::import_review::ObjectName;
use crate::index::Indexed;
use crate::model::*;
use crate::view::referenced_view;

use super::{MergeChoice, MergeConflict, MergeConflictKind, MergeDecisions, MergeValue, NAMED, ROUNDS};

pub(super) const BASE: usize = 0;
pub(super) const OURS: usize = 1;
pub(super) const THEIRS: usize = 2;

fn other(side: usize) -> usize {
    OURS + THEIRS - side
}

/// The model itself.
pub(super) const ROOT: u32 = 0;

/// An object of any of the three models: one per id.
pub(super) struct Node<'m> {
    pub id: &'m str,
    pub sort: ComparedKind,
    /// Its entry in the base, in ours and in theirs, as far as they count.
    pub is: [Option<u32>; 3],
    /// The same, whatever was decided about the id.
    raw: [Option<u32>; 3],
}

/// What an object refers to and what it is in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Links<'m> {
    pub source: Option<&'m str>,
    pub target: Option<&'m str>,
    /// The element, relationship or view a figure or connection stands for.
    pub shows: Option<&'m str>,
    /// The folder, view or figure around it (not for a connection: that is with its source).
    pub container: u32,
}

/// What a later round takes from one side because it did not fit.
#[derive(Default)]
struct Forced {
    ends: HashMap<u32, usize>,
    kind: HashMap<u32, usize>,
    container: HashMap<u32, usize>,
    dropped: HashSet<u32>,
}

pub(super) struct Engine<'m> {
    models: [&'m Model; 3],
    pub sides: [Side<'m>; 3],
    pub nodes: Vec<Node<'m>>,
    pub at: HashMap<&'m str, u32>,
    /// The node of each entry.
    node_of: [Vec<u32>; 3],
    /// Per side and node its two lists: folders or figures, and items or connections.
    pub kids: [Vec<[Vec<u32>; 2]>; 3],
    decisions: &'m MergeDecisions,
    forced: Forced,
    /// All places were taken from ours.
    settled: bool,
    /// The conflicts of the ids themselves.
    fixed: Vec<MergeConflict>,
    /// Those of the round. A conflict about a field goes if its object does.
    now: Vec<(Option<u32>, MergeConflict)>,
    /// Those that forced something, from all rounds.
    later: Vec<MergeConflict>,
    told: HashSet<String>,
}

/// A round.
pub(super) struct Work<'m> {
    pub alive: Vec<bool>,
    pub links: Vec<Links<'m>>,
    /// A conflict says already why it is not there.
    explained: Vec<bool>,
    /// A deleted folder that was decided to stay so.
    refused: Vec<bool>,
    /// Refers to what it did on the other side already.
    reverted: Vec<bool>,
    /// Object and what needs it, sorted; and what came later.
    users: Vec<(u32, u32)>,
    more_users: HashMap<u32, Vec<u32>>,
    /// The figure a connection is stored with.
    pub owner: Vec<u32>,
}

/// Sets of objects that belong together.
struct Groups(Vec<u32>);

impl Groups {
    fn root(&mut self, mut n: u32) -> u32 {
        while self.0[n as usize] != n {
            self.0[n as usize] = self.0[self.0[n as usize] as usize];
            n = self.0[n as usize];
        }
        n
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// The same data; places and the order of incoming connections aside.
pub(super) fn same_data(a: Thing, b: Thing) -> bool {
    match (a, b) {
        (Thing::Folder(a), Thing::Folder(b)) => a.kind == b.kind && a.common == b.common,
        (Thing::Item(Item::Diagram(a)), Thing::Item(Item::Diagram(b))) => a.viewpoint == b.viewpoint && a.common == b.common,
        (Thing::Item(a), Thing::Item(b)) => a == b,
        (Thing::Figure(a), Thing::Figure(b)) => a.kind == b.kind && a.archimate_element == b.archimate_element && a.bounds == b.bounds && a.common == b.common,
        (Thing::Connection(a), Thing::Connection(b)) => {
            a.kind == b.kind
                && (&a.source, &a.target, &a.archimate_relationship) == (&b.source, &b.target, &b.archimate_relationship)
                && a.bendpoints == b.bendpoints
                && a.common == b.common
        }
        _ => false,
    }
}

/// Two objects that cannot be merged field by field: another sort, or another kind of figure.
fn unlike(a: Thing, b: Thing) -> bool {
    a.sort() != b.sort() || (matches!(a.sort(), ComparedKind::Figure | ComparedKind::Connection) && a.kind() != b.kind())
}

impl<'m> Engine<'m> {
    pub fn new(models: [&'m Model; 3], decisions: &'m MergeDecisions) -> Self {
        let sides = models.map(Side::new);
        let mut nodes = vec![Node { id: &models[OURS].common.id, sort: ComparedKind::Model, is: [Some(0); 3], raw: [Some(0); 3] }];
        let mut at: HashMap<&'m str, u32> = HashMap::with_capacity(sides[OURS].entries.len());
        let mut node_of = [vec![ROOT], vec![ROOT], vec![ROOT]];
        for side in [OURS, THEIRS, BASE] {
            for (i, e) in sides[side].entries.iter().enumerate().skip(1) {
                let n = *at.entry(e.id).or_insert_with(|| {
                    nodes.push(Node { id: e.id, sort: e.thing.sort(), is: [None; 3], raw: [None; 3] });
                    nodes.len() as u32 - 1
                });
                nodes[n as usize].raw[side] = Some(i as u32);
                node_of[side].push(n);
            }
        }
        nodes.iter_mut().for_each(|n| n.is = n.raw);
        let mut engine = Engine {
            models,
            sides,
            nodes,
            at,
            node_of,
            kids: Default::default(),
            decisions,
            forced: Forced::default(),
            settled: false,
            fixed: Vec::new(),
            now: Vec::new(),
            later: Vec::new(),
            told: HashSet::new(),
        };
        engine.decide_damaged();
        engine.decide_unlike();
        for side in 0..3 {
            let mut kids = vec![<[Vec<u32>; 2]>::default(); engine.nodes.len()];
            for (i, e) in engine.sides[side].entries.iter().enumerate().skip(1) {
                let n = engine.node_of[side][i];
                if engine.nodes[n as usize].is[side].is_some() {
                    let list = usize::from(!matches!(e.thing, Thing::Folder(_) | Thing::Figure(_)));
                    kids[engine.node_of[side][e.container as usize] as usize][list].push(n);
                }
            }
            engine.kids[side] = kids;
        }
        engine
    }

    // ───────────────────────── looking things up ─────────────────────────

    pub fn model(&self, side: usize) -> &'m Model {
        self.models[side]
    }

    pub fn node(&self, id: &str) -> u32 {
        self.at.get(id).copied().unwrap_or(ROOT)
    }

    fn entry(&self, side: usize, n: u32) -> Option<&Entry<'m>> {
        self.nodes[n as usize].is[side].map(|i| &self.sides[side].entries[i as usize])
    }

    pub fn thing(&self, side: usize, n: u32) -> Option<Thing<'m>> {
        self.entry(side, n).map(|e| e.thing)
    }

    fn sort(&self, n: u32) -> ComparedKind {
        self.nodes[n as usize].sort
    }

    pub fn links(&self, side: usize, n: u32) -> Links<'m> {
        let Some(e) = self.entry(side, n) else { return Links::default() };
        let (source, target) = e.thing.ends().unzip();
        let (shows, container) = match e.thing {
            Thing::Figure(o) => (o.archimate_element.as_deref().or_else(|| referenced_view(o)), e.container),
            Thing::Connection(c) => (c.archimate_relationship.as_deref(), 0),
            _ => (None, e.container),
        };
        Links { source, target, shows, container: self.node_of[side][container as usize] }
    }

    /// Is `n` on this side in `container`?
    pub fn is_in(&self, side: usize, n: u32, container: &str) -> bool {
        self.entry(side, n).is_some() && self.nodes[self.links(side, n).container as usize].id == container
    }

    /// Who deleted it.
    fn deleted_by(&self, n: u32) -> Option<usize> {
        match self.nodes[n as usize].is {
            [Some(_), None, Some(_)] => Some(OURS),
            [Some(_), Some(_), None] => Some(THEIRS),
            _ => None,
        }
    }

    /// What it refers to, as far as any of the models has it, and what a figure is in.
    fn needs(&self, n: u32, l: &Links<'m>) -> [Option<u32>; 4] {
        let find = |id: Option<&str>| id.and_then(|id| self.at.get(id).copied());
        let container = (self.sort(n) == ComparedKind::Figure).then_some(l.container);
        [find(l.source), find(l.target), find(l.shows), container]
    }

    /// The first need that is not there, or is another sort of object now.
    fn missing(&self, w: &Work<'m>, n: u32, l: &Links<'m>) -> Option<u32> {
        use ComparedKind::*;
        let sort = self.sort(n);
        let shown = |m: u32| match sort {
            Connection => matches!(self.sort(m), Relationship),
            _ => matches!(self.sort(m), Element | View | Other),
        };
        let end = |m: u32| match sort {
            Connection => matches!(self.sort(m), Figure | Connection),
            _ => matches!(self.sort(m), Element | Relationship),
        };
        let find = |id: Option<&str>| id.and_then(|id| self.at.get(id).copied());
        let gone = |m: Option<u32>, fits: &dyn Fn(u32) -> bool| m.filter(|m| !w.alive[*m as usize] || !fits(*m));
        gone(find(l.source), &end)
            .or_else(|| gone(find(l.target), &end))
            .or_else(|| gone(find(l.shows), &shown))
            .or_else(|| gone((sort == Figure).then_some(l.container), &|m| matches!(self.sort(m), View | Figure)))
    }

    /// The side that has it: ours, theirs, the base.
    fn seen(&self, n: u32) -> (usize, &Entry<'m>) {
        let node = &self.nodes[n as usize];
        let side = [OURS, THEIRS, BASE].into_iter().find(|side| node.raw[*side].is_some()).expect("a node is in one of the models");
        (side, &self.sides[side].entries[node.raw[side].unwrap_or_default() as usize])
    }

    // ───────────────────────── conflicts ─────────────────────────

    pub fn conflict(&self, kind: MergeConflictKind, n: u32, field: Option<ComparedField>, key: Option<&str>) -> MergeConflict {
        let word = |v: serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let (side, e) = self.seen(n);
        let list = &self.sides[side];
        let object_id = self.nodes[n as usize].id.to_string();
        let mut id = format!("{}:{object_id}", word(serde_json::json!(kind)));
        if let Some(field) = field {
            id += &format!(":{}", word(serde_json::json!(field)));
        }
        if let Some(key) = key {
            id += &format!(":{key}");
        }
        MergeConflict {
            id,
            kind,
            object: self.sort(n),
            object_id,
            name: if n == ROOT { self.models[side].common.name.clone() } else { list.name(e).map(str::to_string) },
            object_type: list.kind(e).filter(|_| !matches!(e.thing, Thing::Folder(_))).map(str::to_string),
            view: e.view.map(|v| &list.entries[v as usize]).map(|v| ObjectName { id: v.id.to_string(), name: list.name(v).map(str::to_string) }),
            field,
            key: key.map(str::to_string),
            base: MergeValue::default(),
            ours: MergeValue::default(),
            theirs: MergeValue::default(),
            about: Vec::new(),
            about_count: 0,
            violation: None,
            default: MergeChoice::Ours,
            chosen: MergeChoice::Ours,
            decided: false,
            information: kind.is_information(),
        }
    }

    pub fn name_about(&self, c: &mut MergeConflict, nodes: &[u32]) {
        let name = |n: &u32| {
            let (side, e) = self.seen(*n);
            ObjectName { id: e.id.to_string(), name: self.sides[side].name(e).map(str::to_string) }
        };
        c.about = nodes.iter().take(NAMED).map(name).collect();
        c.about_count = nodes.len() as u32;
    }

    /// Decide a conflict of this round. `n`: the object it goes with if that is not there in the end.
    pub fn decide(&mut self, n: Option<u32>, mut c: MergeConflict) -> MergeChoice {
        let choice = self.decisions.decide(&mut c);
        self.now.push((n, c));
        choice
    }

    /// Decide a conflict that changes the next round.
    pub fn decide_later(&mut self, mut c: MergeConflict) -> MergeChoice {
        let choice = self.decisions.decide(&mut c);
        if self.told.insert(c.id.clone()) {
            self.later.push(c);
        }
        choice
    }

    pub fn conflicts(&mut self) -> Vec<MergeConflict> {
        let now = std::mem::take(&mut self.now).into_iter().map(|(_, c)| c);
        std::mem::take(&mut self.fixed).into_iter().chain(now).chain(std::mem::take(&mut self.later)).collect()
    }

    fn reference(&self, side: usize, id: Option<&str>) -> MergeValue {
        MergeValue { text: id.map(|id| self.sides[side].named(id)), id: id.map(str::to_string) }
    }

    /// `AssociationRelationship from "A" to "B"`, as this side has it.
    pub fn relation_value(&self, side: usize, r: u32) -> MergeValue {
        let Some((thing, l)) = self.thing(side, r).map(|t| (t, self.links(side, r))) else { return MergeValue::default() };
        let end = |id: Option<&str>| self.sides[side].named(id.unwrap_or_default());
        let text = format!("{}: {} -> {}", thing.kind().unwrap_or_default(), end(l.source), end(l.target));
        MergeValue { text: Some(text), id: Some(self.nodes[r as usize].id.to_string()) }
    }

    /// Where it is on each side.
    pub fn tell_places(&self, c: &mut MergeConflict, n: u32) {
        let place = |side: usize| {
            let Some(e) = self.entry(side, n) else { return MergeValue::default() };
            let list = &self.sides[side];
            let around = &list.entries[e.container as usize];
            let text = match self.sort(n) {
                ComparedKind::Figure => list.named(around.id),
                _ => list.path(e.container),
            };
            MergeValue { text: Some(text), id: Some(around.id.to_string()) }
        };
        (c.base, c.ours, c.theirs) = (place(BASE), place(OURS), place(THEIRS));
    }

    // ───────────────────────── before the first round ─────────────────────────

    /// Take an object as one side has it, or as not there.
    fn take_whole(&mut self, n: u32, side: usize) {
        let node = &mut self.nodes[n as usize];
        for s in 0..3 {
            node.is[s] = node.raw[s].filter(|_| s == side);
        }
        if let Some(i) = node.is[side] {
            node.sort = self.sides[side].entries[i as usize].thing.sort();
        }
    }

    /// Objects with ids that reading a file repaired (story 159). The new ids follow from the content, so
    /// the same damage gives the same ids in all three. But which object keeps the id depends on how many
    /// have it: if both sides changed something there and not all three have the same ids, one id can
    /// be two objects. Then all of them are taken from one side.
    fn decide_damaged(&mut self) {
        let mut groups: BTreeMap<&'m str, BTreeSet<&'m str>> = BTreeMap::new();
        for r in self.models.iter().flat_map(|m| &m.repaired.0) {
            if let Some(was) = &r.was {
                groups.entry(was).or_default().extend([was.as_str(), r.id.as_str()]);
            }
        }
        for (_, ids) in groups {
            let nodes: Vec<u32> = ids.iter().filter_map(|id| self.at.get(id).copied()).collect();
            let has = |side: usize, n: u32| self.nodes[n as usize].raw[side].is_some();
            let same_ids = nodes.iter().all(|n| has(BASE, *n) == has(OURS, *n) && has(BASE, *n) == has(THEIRS, *n));
            let changed = |side: usize| {
                !nodes.iter().all(|n| match (self.thing(BASE, *n), self.thing(side, *n)) {
                    (Some(b), Some(s)) => same_data(b, s),
                    (None, None) => true,
                    _ => false,
                })
            };
            if same_ids || !changed(OURS) || !changed(THEIRS) {
                continue;
            }
            let mut c = self.conflict(MergeConflictKind::DamagedId, nodes[0], None, None);
            let value = |side: usize| {
                let names: Vec<String> =
                    nodes.iter().filter(|n| has(side, **n)).take(NAMED).map(|n| self.sides[side].named(self.nodes[*n as usize].id)).collect();
                MergeValue { text: Some(names.join(", ")), id: None }
            };
            (c.base, c.ours, c.theirs) = (value(BASE), value(OURS), value(THEIRS));
            self.name_about(&mut c, &nodes);
            let side = self.decisions.decide(&mut c).side();
            self.fixed.push(c);
            nodes.into_iter().for_each(|n| self.take_whole(n, side));
        }
    }

    /// An id that names another sort of object on one side: one of them, as a whole.
    fn decide_unlike(&mut self) {
        for n in 1..self.nodes.len() as u32 {
            let [b, o, t] = [BASE, OURS, THEIRS].map(|side| self.thing(side, n));
            let side = match (o, t) {
                (Some(o), Some(t)) if unlike(o, t) => {
                    if b.is_some_and(|b| same_data(b, o)) {
                        THEIRS
                    } else if b.is_some_and(|b| same_data(b, t)) {
                        OURS
                    } else {
                        let mut c = self.conflict(MergeConflictKind::UpdateUpdate, n, Some(ComparedField::Type), None);
                        let value = |t: Option<Thing>| MergeValue { text: t.map(|t| t.kind().unwrap_or("View").to_string()), id: None };
                        (c.base, c.ours, c.theirs) = (value(b), value(Some(o)), value(Some(t)));
                        let side = self.decisions.decide(&mut c).side();
                        self.fixed.push(c);
                        side
                    }
                }
                (o, t) => {
                    // Deleted and made anew as something else: not the object of the base.
                    if let Some((_, now)) = b.zip(o.or(t)).filter(|(b, now)| unlike(*b, *now)) {
                        self.nodes[n as usize].is[BASE] = None;
                        self.nodes[n as usize].sort = now.sort();
                    }
                    continue;
                }
            };
            self.take_whole(n, side);
        }
    }

    // ───────────────────────── a round ─────────────────────────

    /// Merge with what is forced so far. `None`: something more is forced now, merge again; never if this
    /// is the `last` try.
    pub fn round(&mut self, last: bool) -> Option<Model> {
        self.now.clear();
        let size = self.nodes.len();
        let mut w = Work {
            alive: self.nodes.iter().map(|n| n.is[OURS].is_some() || n.is[THEIRS].is_some()).collect(),
            links: Vec::with_capacity(size),
            explained: self.nodes.iter().map(|n| n.is[OURS].is_none() && n.is[THEIRS].is_none()).collect(),
            refused: vec![false; size],
            reverted: vec![false; size],
            users: Vec::new(),
            more_users: HashMap::new(),
            owner: vec![ROOT; size],
        };
        self.decide_deleted(&mut w);
        for n in &self.forced.dropped {
            (w.alive[*n as usize], w.explained[*n as usize]) = (false, true);
        }
        for n in 0..size as u32 {
            let links = if w.alive[n as usize] { self.merge_links(n) } else { Links::default() };
            w.links.push(links);
        }
        for n in 0..size as u32 {
            if w.alive[n as usize] {
                w.users.extend(self.needs(n, &w.links[n as usize]).into_iter().flatten().map(|m| (m, n)));
            }
        }
        w.users.sort_unstable();
        let mut gone = Vec::new();
        for n in 0..size as u32 {
            self.check(&mut w, n, &mut gone);
        }
        self.spread(&mut w, gone);
        self.place_in_folders(&mut w);
        if self.find_cycles(&mut w, last) || self.connect(&mut w, last) {
            return None;
        }
        let model = self.build(&mut w);
        let mut now = std::mem::take(&mut self.now);
        now.retain(|(n, _)| n.is_none_or(|n| w.alive[n as usize]));
        self.now = now;
        Some(model)
    }

    /// What was deleted on one side stays so, unless the other side changed it or refers to it now: that is
    /// a conflict about all that was deleted with it.
    fn decide_deleted(&mut self, w: &mut Work<'m>) {
        use ComparedKind::*;
        let deleted: Vec<u32> = (0..self.nodes.len() as u32).filter(|n| self.deleted_by(*n).is_some()).collect();
        if deleted.is_empty() {
            return;
        }
        let mut groups = Groups((0..self.nodes.len() as u32).collect());
        // What went with something else: Archi's cascade.
        let mut own: HashSet<u32> = HashSet::new();
        for &n in &deleted {
            let by = self.deleted_by(n);
            let l = self.links(BASE, n);
            let find = |id: Option<&str>| id.and_then(|id| self.at.get(id).copied());
            let reasons = match self.sort(n) {
                Figure => [Some(l.container), find(l.shows), None],
                Connection => [find(l.shows), find(l.source), find(l.target)],
                Relationship => [find(l.source), find(l.target), None],
                _ => [None; 3],
            };
            match reasons.into_iter().flatten().find(|m| *m != n && self.deleted_by(*m) == by) {
                Some(reason) => groups.join(n, reason),
                None => drop(own.insert(n)),
            }
        }
        // What the side that kept it did with it.
        let mut essential = vec![false; self.nodes.len()];
        let mut changed: Vec<u32> = Vec::new();
        let mut todo: Vec<u32> = Vec::new();
        for &n in &deleted {
            let kept = other(self.deleted_by(n).unwrap_or(OURS));
            let (Some(before), Some(now)) = (self.thing(BASE, n), self.thing(kept, n)) else { continue };
            if !same_data(before, now) || self.links(BASE, n).container != self.links(kept, n).container {
                changed.push(n);
                essential[n as usize] = true;
                todo.push(n);
            }
        }
        // What it refers to anew: (deleted object, what needs it).
        let mut uses: Vec<(u32, u32)> = Vec::new();
        for n in 1..self.nodes.len() as u32 {
            if self.deleted_by(n).is_some() {
                continue;
            }
            for side in [OURS, THEIRS] {
                if self.entry(side, n).is_none() {
                    continue;
                }
                let (now, before) = (self.links(side, n), self.links(BASE, n));
                let is_new = self.entry(BASE, n).is_none();
                let find = |id: Option<&str>| id.and_then(|id| self.at.get(id).copied());
                let fresh = [
                    find(now.source.filter(|id| Some(*id) != before.source)),
                    find(now.target.filter(|id| Some(*id) != before.target)),
                    find(now.shows.filter(|id| Some(*id) != before.shows)),
                    Some(now.container).filter(|c| is_new || *c != before.container),
                ];
                for m in fresh.into_iter().flatten().filter(|m| self.deleted_by(*m) == Some(other(side))) {
                    if uses.last() != Some(&(m, n)) {
                        uses.push((m, n));
                    }
                    if !essential[m as usize] {
                        essential[m as usize] = true;
                        todo.push(m);
                    }
                }
            }
        }
        // What these cannot be without is part of the same question.
        while let Some(n) = todo.pop() {
            let by = self.deleted_by(n);
            let links = self.links(other(by.unwrap_or(OURS)), n);
            for m in self.needs(n, &links).into_iter().flatten().filter(|m| self.deleted_by(*m) == by) {
                groups.join(n, m);
                if !std::mem::replace(&mut essential[m as usize], true) {
                    todo.push(m);
                }
            }
        }

        #[derive(Default)]
        struct Group {
            head: Option<u32>,
            changed: Vec<u32>,
            uses: Vec<u32>,
        }
        let mut found: BTreeMap<u32, Group> = BTreeMap::new();
        for n in changed {
            found.entry(groups.root(n)).or_default().changed.push(n);
        }
        for (m, n) in uses {
            found.entry(groups.root(m)).or_default().uses.push(n);
        }
        for &n in &deleted {
            if let Some(group) = found.get_mut(&groups.root(n)) {
                // Named after what was deleted itself: the first in the base, whichever side is ours.
                let place = |n: u32| (!own.contains(&n), self.nodes[n as usize].is[BASE]);
                if group.head.is_none_or(|head| place(n) < place(head)) {
                    group.head = Some(n);
                }
            }
        }
        let mut stays: HashMap<u32, bool> = HashMap::new();
        for (root, group) in found {
            let head = group.head.unwrap_or(root);
            let by = self.deleted_by(head).unwrap_or(OURS);
            let kind = if group.changed.is_empty() { MergeConflictKind::DeleteUse } else { MergeConflictKind::DeleteUpdate };
            let mut c = self.conflict(kind, head, None, None);
            let there = |side: usize| self.reference(side, self.entry(side, head).map(|e| e.id));
            (c.base, c.ours, c.theirs) = (there(BASE), there(OURS), there(THEIRS));
            let about: Vec<u32> = group.changed.into_iter().filter(|n| *n != head).chain(group.uses).collect();
            self.name_about(&mut c, &about);
            // Nothing is lost: what one side worked on stays.
            c.default = MergeChoice::of(other(by));
            let side = self.decide(None, c).side();
            stays.insert(root, side != by);
        }
        for n in deleted {
            let i = n as usize;
            let decision = stays.get(&groups.root(n));
            w.alive[i] = decision == Some(&true);
            w.explained[i] = !(w.alive[i] && essential[i]);
            w.refused[i] = decision == Some(&false);
        }
    }

    /// References and place of an object, each from the side that changed it.
    fn merge_links(&mut self, n: u32) -> Links<'m> {
        let forced = |of: &HashMap<u32, usize>| of.get(&n).copied().filter(|side| self.entry(*side, n).is_some());
        let (ends, container) = (forced(&self.forced.ends), forced(&self.forced.container));
        let (o, t) = (self.links(OURS, n), self.links(THEIRS, n));
        let mut l = match (self.entry(OURS, n).is_some(), self.entry(THEIRS, n).is_some()) {
            (true, false) => o,
            (false, _) => t,
            _ if o == t => o,
            _ => {
                let b = self.entry(BASE, n).map(|_| self.links(BASE, n));
                let mut pick = |field, of: fn(&Links<'m>) -> Option<&'m str>| {
                    let [bv, ov, tv] = [b.and_then(|b| of(&b)), of(&o), of(&t)];
                    if ov == tv || (b.is_some() && tv == bv) {
                        return ov;
                    }
                    if b.is_some() && ov == bv {
                        return tv;
                    }
                    let mut c = self.conflict(MergeConflictKind::UpdateUpdate, n, Some(field), None);
                    (c.base, c.ours, c.theirs) = (self.reference(BASE, bv), self.reference(OURS, ov), self.reference(THEIRS, tv));
                    if self.decide(Some(n), c).side() == THEIRS {
                        tv
                    } else {
                        ov
                    }
                };
                let source = pick(ComparedField::Source, |l| l.source);
                let target = pick(ComparedField::Target, |l| l.target);
                let shows = pick(ComparedField::Shows, |l| l.shows);
                let container = if o.container == t.container || b.is_some_and(|b| b.container == t.container) {
                    o.container
                } else if b.is_some_and(|b| b.container == o.container) {
                    t.container
                } else {
                    let field = if self.sort(n) == ComparedKind::Figure { ComparedField::Parent } else { ComparedField::Folder };
                    let mut c = self.conflict(MergeConflictKind::MoveMove, n, Some(field), None);
                    self.tell_places(&mut c, n);
                    let side = self.decide(Some(n), c).side();
                    self.links(side, n).container
                };
                Links { source, target, shows, container }
            }
        };
        if let Some(side) = ends {
            let of = self.links(side, n);
            (l.source, l.target) = (of.source, of.target);
        }
        if let Some(side) = container {
            l.container = self.links(side, n).container;
        }
        l
    }

    /// Take out `n` if something it needs is gone; or let it refer to what it did on the side where all
    /// of that is still there.
    fn check(&mut self, w: &mut Work<'m>, n: u32, gone: &mut Vec<u32>) {
        let i = n as usize;
        while w.alive[i] {
            let Some(missing) = self.missing(w, n, &w.links[i]) else { return };
            let sides = [OURS, THEIRS].into_iter().filter(|side| self.entry(*side, n).is_some());
            let whole = sides.map(|side| self.links(side, n)).find(|l| self.missing(w, n, l).is_none());
            if let Some(links) = whole.filter(|_| !std::mem::replace(&mut w.reverted[i], true)) {
                for m in self.needs(n, &links).into_iter().flatten() {
                    w.more_users.entry(m).or_default().push(n);
                }
                w.links[i] = links;
                continue;
            }
            self.take_out(w, n, Some(missing));
            gone.push(n);
        }
    }

    /// `n` goes; if no conflict told why, that is one.
    fn take_out(&mut self, w: &mut Work<'m>, n: u32, missing: Option<u32>) {
        let i = n as usize;
        w.alive[i] = false;
        if !std::mem::replace(&mut w.explained[i], true) && !missing.is_some_and(|m| w.explained[m as usize] && !w.alive[m as usize]) {
            let mut c = self.conflict(MergeConflictKind::LeftOut, n, None, None);
            let there = |side: usize| self.reference(side, self.entry(side, n).map(|e| e.id));
            (c.base, c.ours, c.theirs) = (there(BASE), there(OURS), there(THEIRS));
            self.name_about(&mut c, missing.as_slice());
            self.decide(None, c);
        }
    }

    /// What needs something of `gone` goes too, and so on.
    fn spread(&mut self, w: &mut Work<'m>, mut gone: Vec<u32>) {
        while let Some(m) = gone.pop() {
            let from = w.users.partition_point(|(of, _)| *of < m);
            let mut users: Vec<u32> = w.users[from..].iter().take_while(|(of, _)| *of == m).map(|(_, n)| *n).collect();
            users.extend(w.more_users.remove(&m).unwrap_or_default());
            for n in users {
                self.check(w, n, &mut gone);
            }
        }
    }

    // ───────────────────────── places ─────────────────────────

    /// The folder around a folder, on a side that has it.
    fn around(&self, folder: u32) -> Option<u32> {
        let node = &self.nodes[folder as usize];
        [OURS, THEIRS, BASE].into_iter().find_map(|side| {
            let e = &self.sides[side].entries[node.raw[side]? as usize];
            matches!(e.thing, Thing::Folder(_)).then(|| self.node_of[side][e.container as usize])
        })
    }

    /// Each folder and folder item in a folder that is there: a deleted one comes back, unless it was
    /// decided that it goes; then its contents move up.
    fn place_in_folders(&mut self, w: &mut Work<'m>) {
        let is_folder = |e: &Self, n: u32| n != ROOT && e.sort(n) == ComparedKind::Folder;
        let placed = |s: ComparedKind| !matches!(s, ComparedKind::Model | ComparedKind::Figure | ComparedKind::Connection);
        let mut todo: Vec<u32> = (1..self.nodes.len() as u32).filter(|n| w.alive[*n as usize] && placed(self.sort(*n))).collect();
        let top = (1..self.nodes.len() as u32).find(|n| w.alive[*n as usize] && is_folder(self, *n) && w.links[*n as usize].container == ROOT);
        let mut gone = Vec::new();
        while let Some(n) = todo.pop() {
            loop {
                let c = w.links[n as usize].container;
                if (c == ROOT && self.sort(n) == ComparedKind::Folder) || (is_folder(self, c) && w.alive[c as usize]) {
                    break;
                }
                let up = self.around(c).filter(|_| is_folder(self, c));
                if let Some(up) = up {
                    if w.refused[c as usize] && up != ROOT {
                        w.links[n as usize].container = up;
                        continue;
                    }
                    w.alive[c as usize] = true;
                    let side = [OURS, THEIRS, BASE].into_iter().find(|side| self.entry(*side, c).is_some()).unwrap_or(BASE);
                    w.links[c as usize] = self.links(side, c);
                    todo.push(c);
                    break;
                }
                // Not in a folder at all, in a file somebody made: the first top-level one.
                match top {
                    Some(top) if top != n => w.links[n as usize].container = top,
                    _ => {
                        self.take_out(w, n, None);
                        gone.push(n);
                        break;
                    }
                }
            }
        }
        self.spread(w, gone);
    }

    /// Folders in each other, figures in each other: they go where one side has them. `true`: merge again.
    fn find_cycles(&mut self, w: &mut Work<'m>, last: bool) -> bool {
        let mut state = vec![0u8; self.nodes.len()];
        let mut cycles: Vec<Vec<u32>> = Vec::new();
        for start in 1..self.nodes.len() as u32 {
            let nests = |n: u32| n != ROOT && w.alive[n as usize] && matches!(self.sort(n), ComparedKind::Folder | ComparedKind::Figure);
            let (mut path, mut n) = (Vec::new(), start);
            while nests(n) && state[n as usize] == 0 {
                state[n as usize] = 1;
                path.push(n);
                n = w.links[n as usize].container;
            }
            if nests(n) && state[n as usize] == 1 {
                cycles.push(path[path.iter().position(|p| *p == n).unwrap_or(0)..].to_vec());
            }
            path.into_iter().for_each(|n| state[n as usize] = 2);
        }
        let found = !cycles.is_empty();
        let cycles_left = if self.settled { std::mem::take(&mut cycles) } else { Vec::new() };
        for cycle in cycles {
            // Named after one that was moved: the first id, whichever side is ours.
            let moved = |n: &u32| self.links(OURS, *n).container != self.links(THEIRS, *n).container;
            let Some(head) = cycle.iter().copied().filter(moved).min_by_key(|n| self.nodes[*n as usize].id).or(cycle.first().copied()) else { continue };
            let field = if self.sort(head) == ComparedKind::Figure { ComparedField::Parent } else { ComparedField::Folder };
            let mut c = self.conflict(MergeConflictKind::Cycle, head, Some(field), None);
            self.tell_places(&mut c, head);
            self.name_about(&mut c, &cycle.iter().copied().filter(|n| *n != head).collect::<Vec<_>>());
            let side = self.decide_later(c).side();
            for n in cycle {
                self.forced.container.insert(n, side);
            }
        }
        if self.settled {
            // Cannot be: but then without them rather than without an end.
            let gone: Vec<u32> = cycles_left.into_iter().flatten().collect();
            gone.iter().for_each(|n| self.take_out(w, *n, None));
            self.spread(w, gone);
            return false;
        }
        if found && last {
            self.settled = true;
            // Every place from ours, but for what only theirs has: two trees never make a circle that way.
            for n in 1..self.nodes.len() as u32 {
                if self.entry(OURS, n).is_some() {
                    self.forced.container.insert(n, OURS);
                }
            }
        }
        found
    }

    /// The figure each connection is stored with. A connection between two views, or on itself, goes, and
    /// so does one with other ends than the relationship it shows. `true`: merge again.
    fn connect(&mut self, w: &mut Work<'m>, last: bool) -> bool {
        // The view of each figure.
        let mut view = vec![ROOT; self.nodes.len()];
        for start in 1..self.nodes.len() as u32 {
            let (mut path, mut n) = (Vec::new(), start);
            while w.alive[n as usize] && self.sort(n) == ComparedKind::Figure && view[n as usize] == ROOT {
                path.push(n);
                n = w.links[n as usize].container;
            }
            let of = if self.sort(n) == ComparedKind::View { n } else { view[n as usize] };
            path.into_iter().for_each(|n| view[n as usize] = of);
        }
        // What goes can let a connection refer to other ends again: look once more, in the end without that.
        let mut tries = 0;
        while self.find_owners(w, &mut view) {
            tries += 1;
            if tries == ROUNDS {
                w.reverted.fill(true);
            }
        }
        w.reverted.fill(true);
        self.fit_connections(w, last)
    }

    /// The figure of each connection, after that of the connections it starts and ends at. `true`: something
    /// did not fit and went.
    fn find_owners(&mut self, w: &mut Work<'m>, view: &mut [u32]) -> bool {
        // 1: on the way, 2: done.
        let mut state = vec![0u8; self.nodes.len()];
        let mut gone = Vec::new();
        for start in 1..self.nodes.len() as u32 {
            let mut todo = vec![start];
            while let Some(&n) = todo.last() {
                let (i, sort) = (n as usize, self.sort(n));
                if state[i] == 2 || !w.alive[i] || !matches!(sort, ComparedKind::Relationship | ComparedKind::Connection) {
                    todo.pop();
                    continue;
                }
                let l = w.links[i];
                let end = |id: Option<&str>| id.and_then(|id| self.at.get(id).copied()).filter(|m| *m != ROOT);
                let ends = [end(l.source), end(l.target)];
                state[i] = 1;
                let open = |m: &u32| state[*m as usize] != 2 && w.alive[*m as usize] && self.sort(*m) == sort;
                let known = |m: u32| [OURS, THEIRS].into_iter().any(|side| [n, m].iter().all(|x| self.links(side, *x) == w.links[*x as usize]));
                // In a circle on one of the sides already: not the merge's doing.
                let next = ends.into_iter().flatten().filter(open).find(|m| state[*m as usize] == 0 || !known(*m));
                match next {
                    Some(m) if state[m as usize] == 0 => {
                        todo.push(m);
                        continue;
                    }
                    Some(m) => {
                        self.take_out(w, n, Some(m).filter(|m| *m != n));
                        gone.push(n);
                    }
                    None if sort == ComparedKind::Connection => {
                        let is_there = |m: &Option<u32>| m.is_none_or(|m| w.alive[m as usize]);
                        let of = ends.map(|m| m.map(|m| view[m as usize]).filter(|v| *v != ROOT));
                        let owner = ends[0].map(|m| if self.sort(m) == ComparedKind::Connection { w.owner[m as usize] } else { m });
                        // An end no model has, in a damaged file: with the figure it is written in.
                        let around = || [OURS, THEIRS].into_iter().find_map(|side| self.entry(side, n).map(|e| self.node_of[side][e.container as usize]));
                        let owner = owner.filter(|m| *m != ROOT).or_else(around).filter(|m| w.alive[*m as usize] && self.sort(*m) == ComparedKind::Figure);
                        let one_view = of[0].is_none() || of[1].is_none() || of[0] == of[1];
                        match owner.filter(|_| ends.iter().all(is_there) && one_view) {
                            Some(owner) => {
                                w.owner[i] = owner;
                                view[i] = view[owner as usize];
                            }
                            None => {
                                self.take_out(w, n, ends.into_iter().flatten().next());
                                gone.push(n);
                            }
                        }
                    }
                    None => {}
                }
                state[i] = 2;
                todo.pop();
            }
        }
        let found = !gone.is_empty();
        self.spread(w, gone);
        found
    }

    /// Connections whose ends show something else than the relationship they stand for connects.
    fn fit_connections(&mut self, w: &mut Work<'m>, last: bool) -> bool {
        let fits = |links: &dyn Fn(u32) -> Links<'m>, c: &Links<'m>| {
            let find = |id: Option<&str>| id.and_then(|id| self.at.get(id).copied());
            let (Some(r), Some(s), Some(t)) = (find(c.shows), find(c.source), find(c.target)) else { return true };
            let r = links(r);
            (links(s).shows, links(t).shows) == (r.source, r.target)
        };
        let mut stale: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for n in 1..self.nodes.len() as u32 {
            if !w.alive[n as usize] || self.sort(n) != ComparedKind::Connection || fits(&|m| w.links[m as usize], &w.links[n as usize]) {
                continue;
            }
            // As it is on a side already: not the merge's doing.
            let known = [OURS, THEIRS].into_iter().any(|side| self.entry(side, n).is_some() && !fits(&|m| self.links(side, m), &self.links(side, n)));
            if let Some(r) = w.links[n as usize].shows.map(|id| self.node(id)).filter(|_| !known) {
                stale.entry(r).or_default().push(n);
            }
        }
        let (mut again, mut gone) = (false, Vec::new());
        for (r, connections) in stale {
            let ends = |l: Links<'m>| (l.source, l.target);
            let mut c = self.conflict(MergeConflictKind::ConnectionEnds, r, None, None);
            (c.base, c.ours, c.theirs) = (self.relation_value(BASE, r), self.relation_value(OURS, r), self.relation_value(THEIRS, r));
            self.name_about(&mut c, &connections);
            let now = ends(w.links[r as usize]);
            // The new ends count.
            c.default = MergeChoice::of(if now == ends(self.links(OURS, r)) { OURS } else { THEIRS });
            let side = self.decide_later(c).side();
            if !last && self.entry(side, r).is_some() && now != ends(self.links(side, r)) && !self.forced.ends.contains_key(&r) {
                self.forced.ends.insert(r, side);
                again = true;
                continue;
            }
            for n in connections {
                (w.alive[n as usize], w.explained[n as usize]) = (false, true);
                gone.push(n);
            }
        }
        self.spread(w, gone);
        again
    }

    // ───────────────────────── after a round ─────────────────────────

    /// The side a concept's type has to come from.
    pub fn forced_kind(&self, n: u32) -> Option<usize> {
        self.forced.kind.get(&n).copied()
    }

    /// Next time without it.
    pub fn leave_out(&mut self, n: u32) {
        self.forced.dropped.insert(n);
    }

    /// Next time a relationship is as `side` has it, and its ends have their types there; if it is not there,
    /// it goes. `false`: it is so already.
    pub fn take_relationship(&mut self, at: Indexed, id: &str, side: usize) -> bool {
        let n = self.node(id);
        let Some(thing) = self.thing(side, n) else { return self.forced.dropped.insert(n) };
        let (links, now) = (self.links(side, n), at.relationship_ends(id));
        let is_so = now.is_some_and(|(kind, s, t)| Some(kind) == thing.kind() && (Some(s), Some(t)) == (links.source, links.target));
        let mut changed = !is_so && !self.forced.ends.contains_key(&n);
        if changed {
            self.forced.ends.insert(n, side);
        }
        let ends = [links.source, links.target].into_iter().flatten().filter_map(|id| Some((self.at.get(id).copied()?, id)));
        for (m, id) in [(n, id)].into_iter().chain(ends) {
            let kind = self.thing(side, m).and_then(|t| t.kind());
            if kind.is_some() && at.concept_type(id) != kind && !self.forced.kind.contains_key(&m) {
                self.forced.kind.insert(m, side);
                changed = true;
            }
        }
        changed
    }

    /// Next time `n` is where `side` has it. `false`: it was so already.
    pub fn place_as(&mut self, n: u32, side: usize) -> bool {
        let new = self.entry(side, n).is_some() && !self.forced.container.contains_key(&n);
        if new {
            self.forced.container.insert(n, side);
        }
        new
    }
}
