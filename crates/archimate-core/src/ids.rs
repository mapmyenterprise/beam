//! Ids that are there twice or missing in a damaged file (story 159; what Archi does with such a
//! file: knowledge/archi-internals/file-format.md §5a).
//!
//! Everything in Beam goes by id: the index, the ops, undo, the diff, sync. So a model whose ids do
//! not tell its objects apart never gets that far: reading a file repairs it ([`repair`]), and so does
//! an editor for a model from elsewhere (an import, a merge). What was changed is kept with the model
//! ([`Model::repaired`]) for the caller to show. Nothing is taken out, and the file is not touched.
//!
//! - **An id twice:** one object keeps it, the others get new ids. References to it lead to the last
//!   object of the kind they can mean, as in Archi; inside a view, to the one in the same view, so a
//!   view that is there twice stays whole both times. A connection starts at the figure it is in.
//! - **No id:** a new one, as Archi does.
//! - A figure first gets back the id its own connections call it by, if no other object has that.
//! - The new ids follow from the content: the same file gives the same ids on every machine.
//!
//! Ids inside what Beam only keeps (the figures of sketches and canvases) stay as they are.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::edit::{walk_folders, walk_objects, IdGen};
use crate::importer::each_view;
use crate::model::*;
use crate::xml::Node;

/// An object that got a new id because its own was missing or another object's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RepairedId {
    /// The id it has now.
    pub id: String,
    /// The id it had, `None` if it had none.
    pub was: Option<String>,
    /// EClass name (`BusinessActor`, `Connection`, …), `Folder`, `Model`, `Profile`.
    pub kind: String,
    /// Its name, or that of the concept it shows; for a relationship without one, its ends.
    pub name: String,
    /// The view a figure or connection is in.
    pub view: Option<String>,
}

/// What reading a model repaired. Says how the model came to be, not what is in it: two models are
/// equal whatever it holds.
#[derive(Debug, Clone, Default)]
pub struct Repairs(pub Vec<RepairedId>);

impl PartialEq for Repairs {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Which object keeps an id that is there twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The last one, the one Archi's references lead to.
    Last,
    /// The first one, the one Beam knew before story 159: for a state it kept then, whose log of
    /// changes means that one.
    First,
}

/// What a reference can mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Class {
    Model,
    Folder,
    Element,
    Relationship,
    /// A view, or an item Beam only keeps (a sketch, a canvas).
    View,
    /// A figure or connection.
    Part,
    Profile,
}

const PROFILE: &str = "profile";

/// Every id in `m`, the empty ones too.
fn each_id<'m>(m: &'m Model, f: &mut dyn FnMut(&'m str)) {
    f(&m.common.id);
    walk_folders(&m.folders, &mut |folder| {
        f(&folder.common.id);
        for item in &folder.items {
            f(item.id().unwrap_or_default());
            if let Item::Diagram(d) = item {
                walk_objects(&d.children, &mut |o| {
                    f(&o.common.id);
                    o.source_connections.iter().for_each(|c| f(&c.common.id));
                });
            }
        }
    });
    m.common.extra_children.iter().filter(|n| n.name == PROFILE).for_each(|p| f(p.attr("id").unwrap_or_default()));
}

/// Is an id missing or there twice?
pub fn is_damaged(m: &Model) -> bool {
    let (mut count, mut damaged) = (0, false);
    each_id(m, &mut |_| count += 1);
    let mut seen = HashSet::with_capacity(count);
    each_id(m, &mut |id| damaged = damaged || id.is_empty() || !seen.insert(id));
    damaged
}

/// Give every object of `m` an id of its own (see the module documentation) and note in
/// [`Model::repaired`] which ones got a new one. A sound model stays as it is.
pub fn repair(m: &mut Model, keep: Keep) {
    if !is_damaged(m) {
        return;
    }
    let mut repaired = recover(m);
    let mut ids = NewIds::new(m, keep);
    ids.give(m);
    ids.follow(m);
    repaired.append(&mut ids.repaired);
    describe(m, &mut repaired);
    m.repaired.0.append(&mut repaired);
}

/// A figure whose id is missing or another object's gets back the one its own connections still call
/// it by, if no object has that.
fn recover(m: &mut Model) -> Vec<RepairedId> {
    fn walk(objects: &mut [DiagramObject], count: &mut HashMap<String, usize>, out: &mut Vec<RepairedId>) {
        for o in objects {
            let id = &mut o.common.id;
            // The first connection of a figure starts at the figure, not at another connection.
            let known = o.source_connections.first().map(|c| &c.source).filter(|s| !s.is_empty() && !count.contains_key(*s)).cloned();
            if let Some(known) = known.filter(|_| id.is_empty() || count.get(id).is_some_and(|n| *n > 1)) {
                count.insert(known.clone(), 1);
                count.entry(id.clone()).and_modify(|n| *n -= 1);
                let was = Some(std::mem::replace(id, known)).filter(|was| !was.is_empty());
                let name = o.common.name.clone().unwrap_or_default();
                out.push(RepairedId { id: id.clone(), was, kind: o.kind.clone(), name, view: None });
            }
            walk(&mut o.children, count, out);
        }
    }
    let (mut count, mut out) = (HashMap::new(), Vec::new());
    each_id(m, &mut |id| *count.entry(id.to_string()).or_insert(0) += 1);
    each_view(&mut m.folders, &mut |d| walk(&mut d.children, &mut count, &mut out));
    out
}

struct NewIds {
    keep: Keep,
    /// The model's id, part of every new one: what is new in two models is not the same.
    model: String,
    /// Every id of the file, also inside what Beam only keeps, and the new ones.
    taken: HashSet<String>,
    /// The ids that are there twice, and how often each is still to come.
    twice: HashMap<String, usize>,
    /// Those of them that an object keeps already.
    kept: HashSet<String>,
    /// How often a new id was made of the same parts.
    made: HashMap<u64, u64>,
    /// What an id that was there twice means now: by class and, for a figure or connection, by view.
    means: HashMap<String, HashMap<(Class, Option<usize>), String>>,
    /// The ids the figures and connections had, in the order of the walk through the views.
    had: Vec<String>,
    /// The number of the view the walk is in.
    view: usize,
    repaired: Vec<RepairedId>,
}

impl NewIds {
    fn new(m: &Model, keep: Keep) -> Self {
        fn nested(n: &Node, taken: &mut HashSet<String>) {
            taken.extend(n.attr("id").map(str::to_string));
            n.children.iter().for_each(|c| nested(c, taken));
        }
        let (mut count, mut taken) = (HashMap::new(), HashSet::new());
        each_id(m, &mut |id| *count.entry(id).or_insert(0) += 1);
        walk_folders(&m.folders, &mut |f| {
            for item in &f.items {
                if let Item::Other(n) = item {
                    nested(n, &mut taken);
                }
            }
        });
        taken.extend(count.keys().map(|id| id.to_string()));
        NewIds {
            keep,
            model: String::new(),
            taken,
            twice: count.into_iter().filter(|(id, n)| *n > 1 && !id.is_empty()).map(|(id, n)| (id.to_string(), n)).collect(),
            kept: HashSet::new(),
            made: HashMap::new(),
            means: HashMap::new(),
            had: Vec::new(),
            view: 0,
            repaired: Vec::new(),
        }
    }

    /// A new id that follows from `parts`.
    fn new_id(&mut self, parts: &[&str]) -> String {
        // FNV-1a: the same on every machine.
        let hash = [self.model.as_str()]
            .iter()
            .chain(parts)
            .fold(0xcbf2_9ce4_8422_2325u64, |hash, part| part.bytes().chain([0xff]).fold(hash, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)));
        let made = self.made.entry(hash).or_default();
        loop {
            *made += 1;
            let id = IdGen::new(hash ^ made.wrapping_mul(0x9e37_79b9_7f4a_7c15)).next_id();
            if self.taken.insert(id.clone()) {
                return id;
            }
        }
    }

    fn note(&mut self, id: &str, was: Option<String>, kind: &str, name: Option<&str>) {
        self.repaired.push(RepairedId { id: id.into(), was, kind: kind.into(), name: name.unwrap_or_default().into(), view: None });
    }

    /// Give the object with `id` in `parent` an id of its own, if it cannot keep the one it has.
    fn own(&mut self, id: &mut String, class: Class, kind: &str, name: Option<&str>, parent: &str) {
        if let Some(left) = self.twice.get_mut(id.as_str()) {
            *left -= 1;
            // The model keeps its id: nothing refers to it, and other files know the model by it.
            let mine = class == Class::Model || self.keep == Keep::First || *left == 0;
            let old = id.clone();
            if !(mine && self.kept.insert(old.clone())) {
                *id = self.new_id(&[&old, kind]);
                self.note(id, Some(old.clone()), kind, name);
            }
            let means = self.means.entry(old).or_default();
            for view in [None, Some(self.view)].into_iter().take(if class == Class::Part { 2 } else { 1 }) {
                let place = means.entry((class, view)).or_insert_with(|| id.clone());
                if self.keep == Keep::Last {
                    place.clone_from(id);
                }
            }
        } else if id.is_empty() {
            *id = self.new_id(&["", kind, parent, name.unwrap_or_default()]);
            self.note(id, None, kind, name);
        }
    }

    fn give(&mut self, m: &mut Model) {
        if m.common.id.is_empty() {
            // Not only from the name, which many models share.
            let parts: Vec<&str> = m.folders.iter().map(|f| f.common.id.as_str()).chain(m.common.name.as_deref()).collect();
            let id = self.new_id(&parts);
            self.note(&id, None, "Model", m.common.name.as_deref());
            m.common.id = id;
        } else {
            self.own(&mut m.common.id, Class::Model, "Model", None, "");
        }
        self.model.clone_from(&m.common.id);
        self.give_folders(&mut m.folders, &m.common.id);
        for p in m.common.extra_children.iter_mut().filter(|n| n.name == PROFILE) {
            self.own_node(p, Class::Profile, "Profile", "");
        }
    }

    /// Sub-folders first, as Archi writes and so reads them.
    fn give_folders(&mut self, folders: &mut [Folder], parent: &str) {
        for f in folders {
            self.own(&mut f.common.id, Class::Folder, "Folder", f.common.name.as_deref(), parent);
            let folder = &f.common.id;
            self.give_folders(&mut f.folders, folder);
            for item in &mut f.items {
                match item {
                    Item::Element(e) => self.own(&mut e.common.id, Class::Element, &e.kind, e.common.name.as_deref(), folder),
                    Item::Relationship(r) => self.own(&mut r.common.id, Class::Relationship, &r.kind, r.common.name.as_deref(), folder),
                    Item::Diagram(d) => {
                        self.own(&mut d.common.id, Class::View, "ArchimateDiagramModel", d.common.name.as_deref(), folder);
                        self.give_objects(&mut d.children, &d.common.id);
                        self.view += 1;
                    }
                    Item::Other(n) => {
                        let kind = n.attr("xsi:type").and_then(|t| t.rsplit(':').next()).unwrap_or_default().to_string();
                        self.own_node(n, Class::View, &kind, folder);
                    }
                }
            }
        }
    }

    fn own_node(&mut self, n: &mut Node, class: Class, kind: &str, parent: &str) {
        let mut id = n.attr("id").unwrap_or_default().to_string();
        self.own(&mut id, class, kind, n.attr("name"), parent);
        if n.attr("id") != Some(&id) {
            n.set_attr("id", id);
        }
    }

    fn give_objects(&mut self, objects: &mut [DiagramObject], parent: &str) {
        for o in objects {
            self.had.push(o.common.id.clone());
            self.own(&mut o.common.id, Class::Part, &o.kind, o.common.name.as_deref(), parent);
            for c in &mut o.source_connections {
                self.had.push(c.common.id.clone());
                let kind = if c.kind.is_empty() { "DiagramModelConnection" } else { &c.kind };
                self.own(&mut c.common.id, Class::Part, kind, c.common.name.as_deref(), &o.common.id);
            }
            self.give_objects(&mut o.children, &o.common.id);
        }
    }

    /// Lead a reference whose id was there twice to the object it means: the first of `classes` there is.
    fn lead(&self, reference: &mut String, classes: &[Class], view: Option<usize>) {
        let Some(means) = self.means.get(reference.as_str()) else { return };
        if let Some(id) = classes.iter().find_map(|c| means.get(&(*c, view)).or_else(|| means.get(&(*c, None)))) {
            reference.clone_from(id);
        }
    }

    /// The same for the ids in a kept attribute.
    fn lead_attr(&self, common: &mut Common, key: &str, class: Class) {
        for (_, value) in common.extra_attrs.iter_mut().filter(|(k, _)| k == key) {
            if value.split_whitespace().any(|id| self.means.contains_key(id)) {
                let mut ids: Vec<String> = value.split_whitespace().map(str::to_string).collect();
                ids.iter_mut().for_each(|id| self.lead(id, &[class], None));
                *value = ids.join(" ");
            }
        }
    }

    /// Let every reference follow (after [`NewIds::give`], in the same order).
    fn follow(&mut self, m: &mut Model) {
        self.view = 0;
        let mut had = std::mem::take(&mut self.had).into_iter();
        self.follow_folders(&mut m.folders, &mut had);
    }

    fn follow_folders(&mut self, folders: &mut [Folder], had: &mut std::vec::IntoIter<String>) {
        for f in folders {
            self.follow_folders(&mut f.folders, had);
            for item in &mut f.items {
                match item {
                    Item::Element(e) => self.lead_attr(&mut e.common, "profiles", Class::Profile),
                    Item::Relationship(r) => {
                        self.lead_attr(&mut r.common, "profiles", Class::Profile);
                        for end in [&mut r.source, &mut r.target] {
                            self.lead(end, &[Class::Element, Class::Relationship], None);
                        }
                    }
                    Item::Diagram(d) => {
                        self.follow_objects(&mut d.children, had);
                        arrive(&mut d.children);
                        self.view += 1;
                    }
                    Item::Other(_) => {}
                }
            }
        }
    }

    fn follow_objects(&self, objects: &mut [DiagramObject], had: &mut std::vec::IntoIter<String>) {
        for o in objects {
            let old = had.next().unwrap_or_default();
            if let Some(e) = &mut o.archimate_element {
                self.lead(e, &[Class::Element], None);
            }
            self.lead_attr(&mut o.common, "model", Class::View);
            // The connections of this figure so far, by the id they had: the next one can start at them.
            let mut own: HashMap<String, String> = HashMap::new();
            for c in &mut o.source_connections {
                let old_id = had.next().unwrap_or_default();
                // The place in the file says where a connection starts, whatever its `source` leads to.
                c.source.clone_from(own.get(&c.source).filter(|_| c.source != old).unwrap_or(&o.common.id));
                self.lead(&mut c.target, &[Class::Part], Some(self.view));
                if let Some(r) = &mut c.archimate_relationship {
                    self.lead(r, &[Class::Relationship], None);
                }
                own.insert(old_id, c.common.id.clone());
            }
            self.follow_objects(&mut o.children, had);
        }
    }
}

/// Which connections end at each object, as a file says it: what is right in the lists there are, then
/// the others in the order of the view.
fn arrive(objects: &mut [DiagramObject]) {
    fn walk(objects: &mut [DiagramObject], arrivals: &mut HashMap<String, Vec<String>>) {
        for o in objects {
            let connections = o.source_connections.iter_mut().map(|c| (&c.common.id, &mut c.target_connections));
            for (id, list) in std::iter::once((&o.common.id, &mut o.target_connections)).chain(connections) {
                let all = arrivals.remove(id).unwrap_or_default();
                let mut left: HashSet<&String> = all.iter().collect();
                list.retain(|c| left.remove(c));
                list.extend(all.iter().filter(|c| left.contains(c)).cloned());
            }
            walk(&mut o.children, arrivals);
        }
    }
    let mut arrivals: HashMap<String, Vec<String>> = HashMap::new();
    walk_objects(objects, &mut |o| {
        o.source_connections.iter().for_each(|c| arrivals.entry(c.target.clone()).or_default().push(c.common.id.clone()));
    });
    walk(objects, &mut arrivals);
}

/// Fill in the names and views the user knows the objects by.
fn describe(m: &Model, repaired: &mut [RepairedId]) {
    let mut names: HashMap<&str, String> = m.elements().map(|e| (e.common.id.as_str(), e.common.name.clone().unwrap_or_default())).collect();
    for r in m.relationships() {
        let end = |id: &str| names.get(id).map(String::as_str).unwrap_or_default();
        let name = r.common.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} → {}", end(&r.source), end(&r.target)));
        names.insert(&r.common.id, name);
    }
    let mut at: HashMap<String, &mut RepairedId> = repaired.iter_mut().map(|r| (r.id.clone(), r)).collect();
    let mut note = |id: &str, concept: Option<&str>, view: Option<&str>| {
        if let Some(r) = at.get_mut(id) {
            r.view = view.map(str::to_string);
            if let Some(name) = concept.and_then(|c| names.get(c)).filter(|_| r.name.is_empty()) {
                r.name.clone_from(name);
            }
        }
    };
    m.relationships().for_each(|r| note(&r.common.id, Some(&r.common.id), None));
    for d in m.diagrams() {
        let view = Some(d.common.name.as_deref().unwrap_or_default());
        walk_objects(&d.children, &mut |o| {
            note(&o.common.id, o.archimate_element.as_deref(), view);
            o.source_connections.iter().for_each(|c| note(&c.common.id, c.archimate_relationship.as_deref(), view));
        });
    }
}
