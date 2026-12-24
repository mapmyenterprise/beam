//! Index of a model (backlog 45, 84): every object with an id, by id, with its container and its
//! position there; concepts by type; relationships by source and by target; diagram objects and
//! connections by the concept they show. With it the model is a graph: [`Indexed::concepts_of`]
//! gives the concepts of some types, [`Indexed::neighbours`] the relationships at a concept,
//! [`Indexed::views_showing`] the views a concept is on, [`Indexed::folder_path`] its folders.
//!
//! The [`Editor`](crate::edit::Editor) keeps one index beside its model and updates it with every op,
//! so finding an object costs a few hash lookups instead of a walk over all folders and views, and
//! the rule checks read concept types and relationship ends from the index alone. Code without an
//! editor builds one with [`ModelIndex::build`] (linear in the model size).
//!
//! Positions are hints: an insert or a removal shifts the siblings behind it, and their entries are
//! not rewritten. A lookup checks the hint first, else searches outward from it and remembers the
//! position found, so a shifted list costs one short search per object.
//!
//! The lists in the index are in the order of the changes, not of the model. The four functions named
//! above return **model order** (the order of [`Model::elements`]: a folder's own items, then its
//! sub-folders), so a result does not depend on how the model came to be. In a broken file with an
//! id twice, the index knows the first object only.

use std::collections::hash_map::Entry as MapEntry;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::model::*;

/// Which relationships of a concept to follow: those starting there, those ending there, or both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Direction {
    #[default]
    Out,
    In,
    Both,
}

/// One relationship at a concept, seen from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Neighbour<'a> {
    pub relationship: &'a str,
    /// The relationship's type.
    pub kind: &'a str,
    /// The concept at its other end (the id as stored: in a broken file it may name nothing).
    pub other: &'a str,
}

/// What an id names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Model,
    Folder,
    Element,
    Relationship,
    Diagram,
    /// Another folder item with an id (a sketch or canvas model, kept verbatim).
    Other,
    /// A diagram object: figure, note, group, image, view reference.
    Object,
    /// A connection on a view.
    Connection,
}

impl Kind {
    fn is_item(self) -> bool {
        matches!(self, Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other)
    }
}

#[derive(Debug)]
struct Entry {
    kind: Kind,
    /// The container: the model (top-level folders), a folder (sub-folders and items), a diagram or a
    /// diagram object (diagram objects), the diagram object that owns a connection.
    parent: Arc<str>,
    /// Position in the container's list when last seen.
    at: AtomicUsize,
    /// Concepts: the type (`BusinessActor`, `ServingRelationship`, …).
    concept: Option<Arc<str>>,
    /// Relationships: source and target concept ids.
    ends: Option<(Arc<str>, Arc<str>)>,
    /// Concepts: position in the list of their type.
    slot: usize,
}

/// See the module documentation.
#[derive(Debug, Default)]
pub struct ModelIndex {
    entries: HashMap<Arc<str>, Entry>,
    /// Relationship ids by source and by target concept, in the order they were added, as Archi's
    /// `getSourceRelationships()` / `getTargetRelationships()` (document order after loading).
    outgoing: HashMap<Arc<str>, Vec<Arc<str>>>,
    incoming: HashMap<Arc<str>, Vec<Arc<str>>>,
    /// Diagram object and connection ids by the concept they show.
    shown_by: HashMap<Arc<str>, Vec<Arc<str>>>,
    /// Concept ids by type, in no particular order. A type stays when its last concept goes.
    by_type: HashMap<Arc<str>, Vec<Arc<str>>>,
    /// An id was there twice or missing: not every object can be found.
    ambiguous: bool,
}

impl Clone for Entry {
    fn clone(&self) -> Self {
        Entry {
            kind: self.kind,
            parent: self.parent.clone(),
            at: AtomicUsize::new(self.at.load(Relaxed)),
            concept: self.concept.clone(),
            ends: self.ends.clone(),
            slot: self.slot,
        }
    }
}

impl Clone for ModelIndex {
    /// Shares the id strings; much cheaper than building an index again.
    fn clone(&self) -> Self {
        ModelIndex {
            entries: self.entries.clone(),
            outgoing: self.outgoing.clone(),
            incoming: self.incoming.clone(),
            shown_by: self.shown_by.clone(),
            by_type: self.by_type.clone(),
            ambiguous: self.ambiguous,
        }
    }
}

/// Positions from the model down to an object: folder path, item, diagram object path, connection.
/// Routes sort in a fixed order that keeps every container before its contents.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Route {
    folders: Vec<usize>,
    item: Option<usize>,
    objects: Vec<usize>,
    connection: Option<usize>,
}

impl Route {
    /// The container's route and the position in it (the last step taken off).
    fn split(mut self) -> Option<(Route, usize)> {
        if let Some(c) = self.connection.take() {
            return Some((self, c));
        }
        if let Some(o) = self.objects.pop() {
            return Some((self, o));
        }
        if let Some(i) = self.item.take() {
            return Some((self, i));
        }
        let f = self.folders.pop()?;
        Some((self, f))
    }
}

/// A place in a model found by id, borrowed mutably.
pub(crate) enum Spot<'m> {
    Model(&'m mut Model),
    Folder(&'m mut Folder),
    Item(&'m mut Item),
    Object(&'m mut DiagramObject),
    Connection(&'m mut Connection),
}

/// Follow a route down a model.
fn follow_mut<'m>(model: &'m mut Model, r: &Route) -> Option<Spot<'m>> {
    let Some((&top, path)) = r.folders.split_first() else { return Some(Spot::Model(model)) };
    let mut folder = model.folders.get_mut(top)?;
    for &i in path {
        folder = folder.folders.get_mut(i)?;
    }
    let Some(i) = r.item else { return Some(Spot::Folder(folder)) };
    let item = folder.items.get_mut(i)?;
    let Some((&first, path)) = r.objects.split_first() else { return Some(Spot::Item(item)) };
    let Item::Diagram(d) = item else { return None };
    let mut object = d.children.get_mut(first)?;
    for &i in path {
        object = object.children.get_mut(i)?;
    }
    match r.connection {
        None => Some(Spot::Object(object)),
        Some(i) => object.source_connections.get_mut(i).map(Spot::Connection),
    }
}

/// Position of `id` in `list`: the hint if it still holds, else the nearest match around it.
fn seek<T>(list: &[T], id: &str, hint: &AtomicUsize, id_of: impl Fn(&T) -> Option<&str>) -> Option<usize> {
    let n = list.len();
    if n == 0 {
        return None;
    }
    let h = hint.load(Relaxed).min(n - 1);
    let hit = |i: usize| id_of(&list[i]) == Some(id);
    for d in 0..n {
        if h >= d && hit(h - d) {
            hint.store(h - d, Relaxed);
            return Some(h - d);
        }
        if d > 0 && h + d < n && hit(h + d) {
            hint.store(h + d, Relaxed);
            return Some(h + d);
        }
        if h < d && h + d >= n {
            break;
        }
    }
    None
}

fn unlist(map: &mut HashMap<Arc<str>, Vec<Arc<str>>>, key: &str, id: &str) {
    if let Some(list) = map.get_mut(key) {
        if let Some(i) = list.iter().position(|x| &**x == id) {
            list.remove(i);
        }
        if list.is_empty() {
            map.remove(key);
        }
    }
}

impl ModelIndex {
    pub fn build(model: &Model) -> Self {
        let mut ix = ModelIndex::default();
        let root = ix.add(&model.common.id, Kind::Model, &Arc::from(""), 0, None, None);
        for (i, f) in model.folders.iter().enumerate() {
            ix.index_folder(f, &root, i);
        }
        ix
    }

    /// Was an id missing or there twice?
    pub(crate) fn is_ambiguous(&self) -> bool {
        self.ambiguous
    }

    /// The stored key for `id`, so ids are shared instead of copied.
    fn key(&self, id: &str) -> Arc<str> {
        self.entries.get_key_value(id).map_or_else(|| Arc::from(id), |(k, _)| k.clone())
    }

    fn type_name(&mut self, name: &str) -> Arc<str> {
        if let Some((t, _)) = self.by_type.get_key_value(name) {
            return t.clone();
        }
        let t: Arc<str> = Arc::from(name);
        self.by_type.insert(t.clone(), Vec::new());
        t
    }

    fn add(&mut self, id: &str, kind: Kind, parent: &Arc<str>, at: usize, concept: Option<Arc<str>>, ends: Option<(Arc<str>, Arc<str>)>) -> Arc<str> {
        let key = self.key(id);
        // A duplicate id keeps its first place; an editor repairs such a model (`ids`).
        self.ambiguous |= id.is_empty() || self.entries.contains_key(&key);
        if let MapEntry::Vacant(place) = self.entries.entry(key.clone()) {
            let list = concept.as_ref().and_then(|t| self.by_type.get_mut(t));
            let slot = list.map_or(0, |list| {
                list.push(key.clone());
                list.len() - 1
            });
            place.insert(Entry { kind, parent: parent.clone(), at: AtomicUsize::new(at), concept, ends, slot });
        }
        key
    }

    /// Forget an id. In the list of its type the last concept takes its place, so the cost does not
    /// grow with the list.
    fn forget(&mut self, id: &str) {
        let Some(gone) = self.entries.remove(id) else { return };
        let Some(list) = gone.concept.and_then(|t| self.by_type.get_mut(&t)) else { return };
        list.swap_remove(gone.slot);
        if let Some(e) = list.get(gone.slot).and_then(|id| self.entries.get_mut(id)) {
            e.slot = gone.slot;
        }
    }

    fn index_folder(&mut self, f: &Folder, parent: &Arc<str>, at: usize) {
        let id = self.add(&f.common.id, Kind::Folder, parent, at, None, None);
        for (i, s) in f.folders.iter().enumerate() {
            self.index_folder(s, &id, i);
        }
        for (i, item) in f.items.iter().enumerate() {
            self.index_item(item, &id, i);
        }
    }

    fn index_item(&mut self, item: &Item, folder: &Arc<str>, at: usize) {
        match item {
            Item::Element(e) => {
                let t = self.type_name(&e.kind);
                self.add(&e.common.id, Kind::Element, folder, at, Some(t), None);
            }
            Item::Relationship(r) => {
                let (t, source, target) = (self.type_name(&r.kind), self.key(&r.source), self.key(&r.target));
                let id = self.add(&r.common.id, Kind::Relationship, folder, at, Some(t), Some((source.clone(), target.clone())));
                self.outgoing.entry(source).or_default().push(id.clone());
                self.incoming.entry(target).or_default().push(id);
            }
            Item::Diagram(d) => {
                let id = self.add(&d.common.id, Kind::Diagram, folder, at, None, None);
                for (i, o) in d.children.iter().enumerate() {
                    self.index_object(o, &id, i);
                }
            }
            Item::Other(n) => {
                if let Some(id) = n.attr("id") {
                    self.add(id, Kind::Other, folder, at, None, None);
                }
            }
        }
    }

    fn index_object(&mut self, o: &DiagramObject, parent: &Arc<str>, at: usize) {
        let id = self.add(&o.common.id, Kind::Object, parent, at, None, None);
        if let Some(e) = &o.archimate_element {
            let e = self.key(e);
            self.shown_by.entry(e).or_default().push(id.clone());
        }
        for (i, c) in o.source_connections.iter().enumerate() {
            self.index_connection(c, &id, i);
        }
        for (i, child) in o.children.iter().enumerate() {
            self.index_object(child, &id, i);
        }
    }

    fn index_connection(&mut self, c: &Connection, owner: &Arc<str>, at: usize) {
        let id = self.add(&c.common.id, Kind::Connection, owner, at, None, None);
        if let Some(r) = &c.archimate_relationship {
            let r = self.key(r);
            self.shown_by.entry(r).or_default().push(id);
        }
    }

    // ── updates, called by the editor's ops ──

    pub(crate) fn add_folder(&mut self, f: &Folder, parent: &str, at: usize) {
        let parent = self.key(parent);
        self.index_folder(f, &parent, at);
    }

    pub(crate) fn add_item(&mut self, item: &Item, folder: &str, at: usize) {
        let folder = self.key(folder);
        self.index_item(item, &folder, at);
    }

    pub(crate) fn add_object(&mut self, o: &DiagramObject, parent: &str, at: usize) {
        let parent = self.key(parent);
        self.index_object(o, &parent, at);
    }

    pub(crate) fn add_connection(&mut self, c: &Connection, owner: &str, at: usize) {
        let owner = self.key(owner);
        self.index_connection(c, &owner, at);
    }

    pub(crate) fn remove_folder(&mut self, f: &Folder) {
        self.forget(&f.common.id);
        for s in &f.folders {
            self.remove_folder(s);
        }
        for item in &f.items {
            self.remove_item(item);
        }
    }

    pub(crate) fn remove_item(&mut self, item: &Item) {
        match item {
            Item::Element(e) => {
                self.forget(&e.common.id);
            }
            Item::Relationship(r) => {
                self.forget(&r.common.id);
                unlist(&mut self.outgoing, &r.source, &r.common.id);
                unlist(&mut self.incoming, &r.target, &r.common.id);
            }
            Item::Diagram(d) => {
                self.forget(&d.common.id);
                for o in &d.children {
                    self.remove_object(o);
                }
            }
            Item::Other(n) => {
                if let Some(id) = n.attr("id") {
                    self.forget(id);
                }
            }
        }
    }

    pub(crate) fn remove_object(&mut self, o: &DiagramObject) {
        self.forget(&o.common.id);
        if let Some(e) = &o.archimate_element {
            unlist(&mut self.shown_by, e, &o.common.id);
        }
        for c in &o.source_connections {
            self.remove_connection(c);
        }
        for child in &o.children {
            self.remove_object(child);
        }
    }

    pub(crate) fn remove_connection(&mut self, c: &Connection) {
        self.forget(&c.common.id);
        if let Some(r) = &c.archimate_relationship {
            unlist(&mut self.shown_by, r, &c.common.id);
        }
    }

    /// `id` now sits at position `at` of `parent`'s list.
    pub(crate) fn moved(&mut self, id: &str, parent: &str, at: usize) {
        let parent = self.key(parent);
        if let Some(e) = self.entries.get_mut(id) {
            e.parent = parent;
            e.at.store(at, Relaxed);
        }
    }

    /// A relationship got new ends. An end that stays keeps its place in the lists.
    pub(crate) fn set_ends(&mut self, id: &str, source: &str, target: &str) {
        let Some((old_source, old_target)) = self.entries.get(id).and_then(|e| e.ends.clone()) else { return };
        let key = self.key(id);
        let (new_source, new_target) = (self.key(source), self.key(target));
        if *old_source != *source {
            unlist(&mut self.outgoing, &old_source, id);
            self.outgoing.entry(new_source.clone()).or_default().push(key.clone());
        }
        if *old_target != *target {
            unlist(&mut self.incoming, &old_target, id);
            self.incoming.entry(new_target.clone()).or_default().push(key);
        }
        if let Some(e) = self.entries.get_mut(id) {
            e.ends = Some((new_source, new_target));
        }
    }

    /// A figure or connection shows another concept.
    pub(crate) fn set_shown(&mut self, id: &str, old: &str, concept: &str) {
        unlist(&mut self.shown_by, old, id);
        let (key, concept) = (self.key(id), self.key(concept));
        self.shown_by.entry(concept).or_default().push(key);
    }

    // ── lookups ──

    pub(crate) fn kind(&self, id: &str) -> Option<Kind> {
        self.entries.get(id).map(|e| e.kind)
    }

    /// The place of `id` in `model`, borrowed mutably.
    pub(crate) fn spot_mut<'m>(&self, model: &'m mut Model, id: &str) -> Option<Spot<'m>> {
        let route = Indexed { model, index: self }.find(id)?.route;
        follow_mut(model, &route)
    }

    /// The container of `id` (borrowed mutably), `id`'s kind and its position in the container.
    pub(crate) fn slot_mut<'m>(&self, model: &'m mut Model, id: &str) -> Option<(Kind, Spot<'m>, usize)> {
        let found = Indexed { model, index: self }.find(id)?;
        let (container, at) = found.route.split()?;
        Some((found.kind, follow_mut(model, &container)?, at))
    }

    /// Is `id` the object `ancestor` or inside it (diagram objects; folders)?
    pub(crate) fn is_within(&self, id: &str, ancestor: &str) -> bool {
        let mut cur = id;
        while let Some(e) = self.entries.get(cur) {
            if cur == ancestor {
                return true;
            }
            if e.kind == Kind::Model {
                break;
            }
            cur = &e.parent;
        }
        false
    }

    /// Differences to `other` (used by tests to compare an index kept up to date with a fresh
    /// one): ids, kinds, containers, concept data and the lists; positions and list order aside.
    /// Types without concepts count as absent.
    pub fn mismatches(&self, other: &ModelIndex) -> Vec<String> {
        let mut out = Vec::new();
        for (id, e) in &self.entries {
            match other.entries.get(id) {
                None => out.push(format!("{id}: extra")),
                Some(o) if (e.kind, &e.parent, &e.concept, &e.ends) != (o.kind, &o.parent, &o.concept, &o.ends) => {
                    out.push(format!("{id}: {:?} in {} ≠ {:?} in {}", e.kind, e.parent, o.kind, o.parent))
                }
                _ => {}
            }
        }
        out.extend(other.entries.keys().filter(|id| !self.entries.contains_key(*id)).map(|id| format!("{id}: missing")));
        for (id, e) in &self.entries {
            if e.concept.as_ref().is_some_and(|t| self.by_type.get(t).and_then(|list| list.get(e.slot)) != Some(id)) {
                out.push(format!("{id}: not at its place in the list of its type"));
            }
        }
        for (name, mine, theirs) in [
            ("type", &self.by_type, &other.by_type),
            ("outgoing", &self.outgoing, &other.outgoing),
            ("incoming", &self.incoming, &other.incoming),
            ("shown by", &self.shown_by, &other.shown_by),
        ] {
            let sorted = |m: &HashMap<Arc<str>, Vec<Arc<str>>>| {
                let mut v: Vec<(Arc<str>, Vec<Arc<str>>)> = m
                    .iter()
                    .filter(|(_, l)| !l.is_empty())
                    .map(|(k, l)| {
                        (k.clone(), {
                            let mut l = l.clone();
                            l.sort();
                            l
                        })
                    })
                    .collect();
                v.sort();
                v
            };
            if sorted(mine) != sorted(theirs) {
                out.push(format!("{name} lists differ"));
            }
        }
        out.sort();
        out
    }
}

/// Where an id is: its route and the objects along the way.
#[derive(Debug, Clone)]
pub(crate) struct Found<'m> {
    pub kind: Kind,
    pub route: Route,
    /// The folder itself, or the folder holding the item.
    pub folder: Option<&'m Folder>,
    pub item: Option<&'m Item>,
    pub diagram: Option<&'m Diagram>,
    /// The diagram object itself, or the one owning the connection.
    pub object: Option<&'m DiagramObject>,
    pub connection: Option<&'m Connection>,
}

/// [`Indexed::concepts_of`] walks the model if it asks for more than one concept in this many.
const WALK_FROM: usize = 32;

/// For callers without an index: builds one for a single question (linear in the model size).
pub(crate) fn with_index<T>(model: &Model, ask: impl FnOnce(Indexed) -> T) -> T {
    ask(Indexed { model, index: &ModelIndex::build(model) })
}

/// A model with its index: lookups by id, and the model as a graph.
#[derive(Debug, Clone, Copy)]
pub struct Indexed<'a> {
    pub model: &'a Model,
    pub index: &'a ModelIndex,
}

impl<'a> Indexed<'a> {
    pub(crate) fn find(&self, id: &str) -> Option<Found<'a>> {
        let entries = &self.index.entries;
        let first = entries.get(id)?;
        // Ancestors from the object up to the model.
        let mut chain: Vec<(&str, &Entry)> = Vec::with_capacity(8);
        let (mut cur, mut e) = (id, first);
        while e.kind != Kind::Model {
            chain.push((cur, e));
            cur = &e.parent;
            e = entries.get(cur)?;
        }
        if cur != self.model.common.id {
            return None;
        }
        let mut f = Found { kind: first.kind, route: Route::default(), folder: None, item: None, diagram: None, object: None, connection: None };
        for (id, e) in chain.into_iter().rev() {
            match e.kind {
                Kind::Folder => {
                    let list = f.folder.map_or(&self.model.folders, |p| &p.folders);
                    let i = seek(list, id, &e.at, |x| Some(x.common.id.as_str()))?;
                    f.route.folders.push(i);
                    f.folder = Some(&list[i]);
                }
                Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other => {
                    let list = &f.folder?.items;
                    let i = seek(list, id, &e.at, Item::id)?;
                    f.route.item = Some(i);
                    f.item = Some(&list[i]);
                    if let Item::Diagram(d) = &list[i] {
                        f.diagram = Some(d);
                    }
                }
                Kind::Object => {
                    let list = match f.object {
                        Some(o) => &o.children,
                        None => &f.diagram?.children,
                    };
                    let i = seek(list, id, &e.at, |x| Some(x.common.id.as_str()))?;
                    f.route.objects.push(i);
                    f.object = Some(&list[i]);
                }
                Kind::Connection => {
                    let list = &f.object?.source_connections;
                    let i = seek(list, id, &e.at, |x| Some(x.common.id.as_str()))?;
                    f.route.connection = Some(i);
                    f.connection = Some(&list[i]);
                }
                Kind::Model => return None,
            }
        }
        Some(f)
    }

    pub fn kind(&self, id: &str) -> Option<Kind> {
        self.index.kind(id)
    }

    /// Position-based sort key: containers before their contents, siblings in list order.
    pub(crate) fn route(&self, id: &str) -> Option<Route> {
        self.find(id).map(|f| f.route)
    }

    /// Position of `id` in its container's list.
    pub(crate) fn position(&self, id: &str) -> Option<usize> {
        self.route(id)?.split().map(|(_, at)| at)
    }

    /// Where an element, relationship or view is, as a number the caller gives its folder and the
    /// position there: one lookup and one short search, no walk down.
    pub(crate) fn locate(&self, id: &str, folder: impl FnOnce(&str) -> Option<(u32, &'a Folder)>) -> Option<(u32, usize)> {
        let e = self.index.entries.get(id).filter(|e| matches!(e.kind, Kind::Element | Kind::Relationship | Kind::Diagram))?;
        let (number, folder) = folder(&e.parent)?;
        Some((number, seek(&folder.items, id, &e.at, Item::id)?))
    }

    /// The container's id: folder, diagram, diagram object, or the model for a top-level folder.
    pub fn parent(&self, id: &str) -> Option<&'a str> {
        self.index.entries.get(id).filter(|e| e.kind != Kind::Model).map(|e| &*e.parent)
    }

    /// Type of a concept (`BusinessActor`, `ServingRelationship`, …); `None` for other ids.
    pub fn concept_type(&self, id: &str) -> Option<&'a str> {
        self.index.entries.get(id)?.concept.as_deref()
    }

    /// Is `id` an element or a relationship?
    pub fn is_concept(&self, id: &str) -> bool {
        matches!(self.kind(id), Some(Kind::Element | Kind::Relationship))
    }

    /// Type, source and target of a relationship.
    pub fn relationship_ends(&self, id: &str) -> Option<(&'a str, &'a str, &'a str)> {
        let e = self.index.entries.get(id)?;
        let (s, t) = e.ends.as_ref()?;
        Some((e.concept.as_deref()?, s, t))
    }

    /// Ids of the relationships starting at `concept`, in Archi's order. `len()` costs one lookup.
    pub fn outgoing(&self, concept: &str) -> impl ExactSizeIterator<Item = &'a str> {
        self.index.outgoing.get(concept).map_or(&[][..], |list| list).iter().map(|id| &**id)
    }

    /// Ids of the relationships ending at `concept`, in Archi's order. `len()` costs one lookup.
    pub fn incoming(&self, concept: &str) -> impl ExactSizeIterator<Item = &'a str> {
        self.index.incoming.get(concept).map_or(&[][..], |list| list).iter().map(|id| &**id)
    }

    /// The relationships at `concept` whose type `wanted` accepts, with the concept at the other
    /// end: those starting there, then those ending there, each in model order. A relationship from
    /// a concept to itself is in both.
    pub fn neighbours(&self, concept: &str, direction: Direction, wanted: impl Fn(&str) -> bool) -> Vec<Neighbour<'a>> {
        let mut out = Vec::new();
        let mut take = |ids: &mut dyn Iterator<Item = &'a str>, outgoing: bool| {
            let ids = ids.filter(|id| self.concept_type(id).is_some_and(&wanted));
            out.extend(self.in_model_order(ids).into_iter().filter_map(|relationship| {
                let (kind, source, target) = self.relationship_ends(relationship)?;
                Some(Neighbour { relationship, kind, other: if outgoing { target } else { source } })
            }));
        };
        if direction != Direction::In {
            take(&mut self.outgoing(concept), true);
        }
        if direction != Direction::Out {
            take(&mut self.incoming(concept), false);
        }
        out
    }

    /// How many concepts have a type that `wanted` accepts; costs one step per type.
    pub fn count_of(&self, wanted: impl Fn(&str) -> bool) -> usize {
        self.index.by_type.iter().filter(|(t, _)| wanted(t)).map(|(_, list)| list.len()).sum()
    }

    /// The concepts with a type that `wanted` accepts (asked once per type), in model order.
    pub fn concepts_of(&self, wanted: impl Fn(&str) -> bool) -> Vec<&'a Item> {
        let types: Vec<(&str, &Vec<Arc<str>>)> = self.index.by_type.iter().map(|(t, list)| (&**t, list)).filter(|(t, _)| wanted(t)).collect();
        let count = types.iter().map(|(_, list)| list.len()).sum();
        // Few of them are found by id and sorted; for more, one walk over the model is faster.
        if count < self.count_of(|_| true) / WALK_FROM {
            let ids = types.iter().flat_map(|(_, list)| list.iter()).map(|id| &**id);
            return self.in_model_order(ids).into_iter().filter_map(|id| self.item(id)).collect();
        }
        let mut out = Vec::with_capacity(count);
        for f in self.model.all_folders() {
            out.extend(f.items.iter().filter(|item| {
                let kind = match item {
                    Item::Element(e) => &e.kind,
                    Item::Relationship(r) => &r.kind,
                    _ => return false,
                };
                types.iter().any(|(t, _)| t == kind)
            }));
        }
        out
    }

    /// Ids of the diagram objects and connections showing `concept`.
    pub fn shown_by(&self, concept: &str) -> impl ExactSizeIterator<Item = &'a str> {
        self.index.shown_by.get(concept).map_or(&[][..], |list| list).iter().map(|id| &**id)
    }

    /// The views that show `concept`, each once, in model order.
    pub fn views_showing(&self, concept: &str) -> Vec<&'a Diagram> {
        let mut views: Vec<&Diagram> = self.shown_by(concept).filter_map(|id| self.diagram_of(id)).collect();
        if views.len() > 1 {
            views.sort_by_cached_key(|d| self.route(&d.common.id));
            views.dedup_by(|a, b| a.common.id == b.common.id);
        }
        views
    }

    /// The folders `id` is in, from the top-level one down; a folder's own path ends with itself.
    pub fn folder_path(&self, id: &str) -> Vec<&'a Folder> {
        let Some(found) = self.find(id) else { return Vec::new() };
        let mut list = &self.model.folders;
        let step = |i: usize| {
            let f = &list[i];
            list = &f.folders;
            f
        };
        found.route.folders.into_iter().map(step).collect()
    }

    /// `ids` as they stand in the model. The lists above keep the order of this session's changes,
    /// which another client or the server need not share: a command that makes ids or ops from them
    /// goes through this, so that it does the same everywhere.
    pub(crate) fn in_model_order(&self, ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        let mut ids: Vec<&str> = ids.collect();
        if ids.len() > 1 {
            ids.sort_by_cached_key(|id| self.route(id));
        }
        ids
    }

    /// The relationships starting at `concept`, then those ending there, each in model order.
    pub(crate) fn relationships_of(&self, concept: &str) -> Vec<&'a str> {
        let mut out = self.in_model_order(self.outgoing(concept));
        out.extend(self.in_model_order(self.incoming(concept)));
        out
    }

    pub fn common(&self, id: &str) -> Option<&'a Common> {
        let f = self.find(id)?;
        match f.kind {
            Kind::Model => Some(&self.model.common),
            Kind::Folder => f.folder.map(|x| &x.common),
            Kind::Element | Kind::Relationship | Kind::Diagram => match f.item? {
                Item::Element(e) => Some(&e.common),
                Item::Relationship(r) => Some(&r.common),
                Item::Diagram(d) => Some(&d.common),
                Item::Other(_) => None,
            },
            Kind::Other => None,
            Kind::Object => f.object.map(|o| &o.common),
            Kind::Connection => f.connection.map(|c| &c.common),
        }
    }

    pub fn folder(&self, id: &str) -> Option<&'a Folder> {
        (self.kind(id)? == Kind::Folder).then(|| self.find(id)?.folder).flatten()
    }

    /// A folder item: element, relationship, view or kept-verbatim item.
    pub fn item(&self, id: &str) -> Option<&'a Item> {
        self.kind(id)?.is_item().then(|| self.find(id)?.item).flatten()
    }

    pub fn element(&self, id: &str) -> Option<&'a Element> {
        match self.item(id)? {
            Item::Element(e) => Some(e),
            _ => None,
        }
    }

    pub fn relationship(&self, id: &str) -> Option<&'a Relationship> {
        match self.item(id)? {
            Item::Relationship(r) => Some(r),
            _ => None,
        }
    }

    pub fn diagram(&self, id: &str) -> Option<&'a Diagram> {
        match self.item(id)? {
            Item::Diagram(d) => Some(d),
            _ => None,
        }
    }

    /// A diagram object and the view it is on.
    pub fn object(&self, id: &str) -> Option<(&'a Diagram, &'a DiagramObject)> {
        if self.kind(id)? != Kind::Object {
            return None;
        }
        let f = self.find(id)?;
        Some((f.diagram?, f.object?))
    }

    /// A connection with its view and the diagram object that owns it (holds it in its
    /// `sourceConnections`).
    pub fn connection(&self, id: &str) -> Option<(&'a Diagram, &'a DiagramObject, &'a Connection)> {
        if self.kind(id)? != Kind::Connection {
            return None;
        }
        let f = self.find(id)?;
        Some((f.diagram?, f.object?, f.connection?))
    }

    /// The view a diagram object or connection is on.
    pub fn diagram_of(&self, id: &str) -> Option<&'a Diagram> {
        match self.kind(id)? {
            Kind::Object | Kind::Connection => self.find(id)?.diagram,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_finds_shifted_positions_and_remembers_them() {
        let list: Vec<Option<&str>> = vec![Some("a"), Some("b"), Some("c"), Some("d")];
        let hint = AtomicUsize::new(3);
        assert_eq!(seek(&list, "b", &hint, |x| *x), Some(1));
        assert_eq!(hint.load(Relaxed), 1);
        let far = AtomicUsize::new(99);
        assert_eq!(seek(&list, "a", &far, |x| *x), Some(0));
        assert_eq!(seek(&list, "x", &far, |x| *x), None);
        assert_eq!(seek(&Vec::<Option<&str>>::new(), "a", &far, |x| *x), None);
    }

    #[test]
    fn routes_sort_containers_first_and_siblings_in_order() {
        let r = |folders: &[usize], item: Option<usize>| Route { folders: folders.to_vec(), item, ..Default::default() };
        assert!(r(&[0], None) < r(&[0], Some(0)));
        assert!(r(&[0], Some(1)) < r(&[0], Some(2)));
        assert!(r(&[0], Some(9)) < r(&[1], None));
    }
}
