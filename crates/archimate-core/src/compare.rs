//! Compare two states of a model (backlog 59): what a reader wants to know about the difference,
//! object by object and field by field, with the value before and after.
//!
//! The [`diff`](crate::edit::diff) gives the ops that turn one model into the other; this module
//! reads the two models side by side instead, because ops are the wrong words for a reader (an
//! element of another type is one change to him, not a removal and an insertion). Both see the same
//! differences: [`compare`] reports nothing exactly when the diff is empty (`tests/compare.rs`).
//!
//! - It takes any two models: a file, an earlier state of the open model
//!   ([`Editor::model_at`](crate::edit::Editor::model_at)), later a release (56) or a branch (57).
//!   Swapped, it gives the mirrored result.
//! - Objects are matched by id. An import that matches by other things gives the objects the ids they
//!   have here first ([`import_review`](crate::import_review)). An id that names another sort of
//!   object now (an element, then a view) counts as removed and added.
//! - Every field says what it is about ([`Aspect`]): the meaning, the layout of a view, or only an
//!   order. What Beam does not know (kept XML) counts as meaning, so nobody hides it by accident.
//! - The contents of a view that was added or removed as a whole are counted, not listed.
//! - Two models that share (nearly) nothing are not listed at all, only counted, unless asked.
//!
//! Linear in the size of the models; what did not change costs one comparison.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::model::*;
use crate::text::{self, word};
use crate::xml::{self, Node};

/// What sort of thing a compared object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ComparedKind {
    Model,
    Folder,
    Element,
    Relationship,
    View,
    /// A figure on a view: element, group, note, image, view reference.
    Figure,
    /// A connection on a view.
    Connection,
    /// A folder entry Beam keeps without reading it (a sketch, a canvas).
    Other,
}

/// How an object differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ObjectChangeKind {
    Added,
    Removed,
    Changed,
    /// Only its place is another one: the folder, the view, the figure around it or the position.
    Moved,
}

/// What a difference is about, the weightiest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Aspect {
    /// What the model says.
    Meaning,
    /// How a view looks: positions, sizes, nesting, colours, bendpoints.
    Layout,
    /// The same content in another order or written another way in the file.
    Order,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ComparedField {
    /// The model's id: these are two models, or copies with ids of their own.
    Id,
    Name,
    /// The type of a concept or figure (`BusinessActor`, `Note`).
    Type,
    Documentation,
    Purpose,
    Viewpoint,
    /// A note's text.
    Text,
    /// A user property (`key`); `None` before = added, `None` after = removed.
    Property,
    /// The specialization of a concept; on the model (`key`: its name) a specialization itself.
    Specialization,
    /// A stored attribute (`key`, e.g. `accessType`, `fillColor`).
    Attribute,
    /// A feature (`key`, e.g. `labelExpression`).
    Feature,
    /// A relationship's or connection's source.
    Source,
    Target,
    /// The folder a concept, view or folder is in, as a path.
    Folder,
    /// The concept or view a figure or connection stands for.
    Shows,
    /// The view a figure is on.
    View,
    /// The figure a figure is in (`None`: directly on the view).
    Parent,
    /// `x, y` in the figure around it.
    Position,
    /// `width × height`; `-1` stands for the default size.
    Size,
    /// The bendpoints as offsets from both ends: `x, y | x, y`, one after the other.
    Bendpoints,
    /// An image of the model (`key`: its path), as its size in bytes.
    Image,
    /// The version of the file format.
    Version,
    /// Kept XML content (`key`: the element's name), as text.
    Other,
    /// The order of a list (`key`: `folders`, `contents`, `figures`, `connections`, `properties` or
    /// `incoming`), as names from the first to the last place that differs. Objects of one name make
    /// two orders look the same.
    Order,
    /// Nothing but the way it is written in the file differs (the order of attributes, an empty
    /// value for a missing one).
    Stored,
}

/// One difference of an object.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FieldDifference {
    pub field: ComparedField,
    pub key: Option<String>,
    /// `None`: not there. For a reference the name of what it names.
    pub before: Option<String>,
    pub after: Option<String>,
    /// The id behind a reference (source, target, folder, …).
    pub before_id: Option<String>,
    pub after_id: Option<String>,
    pub aspect: Aspect,
}

/// An object as it is in one of the two models.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ObjectState {
    /// Its name; a figure's or connection's is that of the concept it shows, a note's the beginning
    /// of its text.
    pub name: Option<String>,
    /// The type of a concept (for a figure: of the concept it shows), a figure's own (`Note`), a
    /// top-level folder's (`business`).
    pub kind: Option<String>,
    /// The folder it is in (figures and connections: the folder of their view).
    pub folder: Option<String>,
    /// The view of a figure or connection.
    pub view: Option<String>,
    /// The concept or view a figure or connection stands for.
    pub shows: Option<String>,
    /// The names (or types) of what a relationship or connection connects.
    pub ends: Option<(String, String)>,
}

/// One object that differs. An added or removed one lists its data as fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ObjectChange {
    pub id: String,
    pub object: ComparedKind,
    pub change: ObjectChangeKind,
    /// The weightiest of its fields; an added or removed object is always about the meaning.
    pub aspect: Aspect,
    pub before: Option<ObjectState>,
    pub after: Option<ObjectState>,
    pub fields: Vec<FieldDifference>,
}

/// A view that differs itself or in its contents.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ComparedView {
    pub id: String,
    pub name: Option<String>,
    pub folder: Option<String>,
    pub in_before: bool,
    pub in_after: bool,
    /// Figures and connections. On a view that was added or removed as a whole: how many it has,
    /// they are not among the changes.
    pub added: u32,
    pub removed: u32,
    pub changed: u32,
    pub moved: u32,
}

/// A folder of either model that holds something that differs, or such a folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ComparedFolder {
    pub id: String,
    pub name: Option<String>,
    /// `None`: a top-level folder.
    pub parent: Option<String>,
}

/// How many objects of one sort differ, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ComparedCount {
    pub object: ComparedKind,
    pub added: u32,
    pub removed: u32,
    pub changed: u32,
    pub moved: u32,
    /// How many of the changed and moved ones differ in layout or order only.
    pub looks_only: u32,
}

/// One of the two models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ComparedModel {
    pub id: String,
    pub name: Option<String>,
    pub elements: u32,
    pub relationships: u32,
    pub views: u32,
}

/// The result of [`compare`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Comparison {
    pub before: ComparedModel,
    pub after: ComparedModel,
    /// Elements, relationships and views that are in both.
    pub shared: u32,
    /// `false`: two models with (nearly) nothing in common. `changes` is empty then, unless the
    /// comparison was asked for anyway.
    pub related: bool,
    /// Per sort of object that differs.
    pub counts: Vec<ComparedCount>,
    /// Folders, a folder before those in it, in the model's order.
    pub folders: Vec<ComparedFolder>,
    pub views: Vec<ComparedView>,
    /// In the order of the model now, then what was removed in its old order.
    pub changes: Vec<ObjectChange>,
}

/// Two models with other ids are related when they share at least this part (1/n) of the objects of
/// the smaller one.
const RELATED_PART: u32 = 10;
/// Characters of a note's text that serve as its name.
const NOTE_PART: usize = 60;
/// Names listed for an order.
const ORDER_NAMES: usize = 30;

/// Appearance attributes and features of figures, connections and views (`IFillColor`, `ILineObject`,
/// `ITextAlignment`, … and Archi's features on `IDiagramModelArchimateObject`). Others count as meaning.
const LOOKS: [&str; 26] = [
    "alpha",
    "background",
    "borderColor",
    "borderType",
    "connectionRouterType",
    "deriveElementLineColor",
    "fillColor",
    "font",
    "fontColor",
    "gradient",
    "iconColor",
    "iconVisible",
    "imagePath",
    "imagePosition",
    "imageSource",
    "labelExpression",
    "legend",
    "lineAlpha",
    "lineColor",
    "lineStyle",
    "lineWidth",
    "nameVisible",
    "textAlignment",
    "textPosition",
    "textRelativePosition",
    "type",
];

// ───────────────────────── the two models as lists ─────────────────────────

#[derive(Clone, Copy)]
pub(crate) enum Thing<'m> {
    Model(&'m Model),
    Folder(&'m Folder),
    Item(&'m Item),
    Figure(&'m DiagramObject),
    Connection(&'m Connection),
}

impl<'m> Thing<'m> {
    pub(crate) fn sort(self) -> ComparedKind {
        match self {
            Thing::Model(_) => ComparedKind::Model,
            Thing::Folder(_) => ComparedKind::Folder,
            Thing::Item(Item::Element(_)) => ComparedKind::Element,
            Thing::Item(Item::Relationship(_)) => ComparedKind::Relationship,
            Thing::Item(Item::Diagram(_)) => ComparedKind::View,
            Thing::Item(Item::Other(_)) => ComparedKind::Other,
            Thing::Figure(_) => ComparedKind::Figure,
            Thing::Connection(_) => ComparedKind::Connection,
        }
    }

    pub(crate) fn common(self) -> Option<&'m Common> {
        Some(match self {
            Thing::Model(m) => &m.common,
            Thing::Folder(f) => &f.common,
            Thing::Item(Item::Element(e)) => &e.common,
            Thing::Item(Item::Relationship(r)) => &r.common,
            Thing::Item(Item::Diagram(d)) => &d.common,
            Thing::Item(Item::Other(_)) => return None,
            Thing::Figure(o) => &o.common,
            Thing::Connection(c) => &c.common,
        })
    }

    /// The type name, where there is one.
    pub(crate) fn kind(self) -> Option<&'m str> {
        match self {
            Thing::Item(Item::Element(e)) => Some(&e.kind),
            Thing::Item(Item::Relationship(r)) => Some(&r.kind),
            Thing::Item(Item::Other(n)) => n.attr("xsi:type"),
            Thing::Figure(o) => Some(&o.kind),
            Thing::Connection(c) => Some(&c.kind),
            Thing::Folder(f) => f.kind.as_deref(),
            _ => None,
        }
    }

    /// The concept or view it stands for.
    pub(crate) fn shows(self) -> Option<&'m str> {
        match self {
            Thing::Figure(o) => o.archimate_element.as_deref().or_else(|| o.common.extra_attrs.iter().find(|(k, _)| k == "model").map(|(_, v)| v.as_str())),
            Thing::Connection(c) => c.archimate_relationship.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn ends(self) -> Option<(&'m str, &'m str)> {
        match self {
            Thing::Item(Item::Relationship(r)) => Some((&r.source, &r.target)),
            Thing::Connection(c) => Some((&c.source, &c.target)),
            _ => None,
        }
    }
}

pub(crate) struct Entry<'m> {
    pub id: &'m str,
    pub thing: Thing<'m>,
    /// Its container and view as positions in the list (the model is the first).
    pub container: u32,
    pub view: Option<u32>,
    /// Its place in the container's list.
    at: u32,
}

/// Every object of a model in document order, and where to find an id.
pub(crate) struct Side<'m> {
    pub entries: Vec<Entry<'m>>,
    by_id: HashMap<&'m str, u32>,
    /// Further objects with an id that is taken (a broken file, kept entries without an id).
    repeated: HashMap<&'m str, Vec<u32>>,
}

impl<'m> Side<'m> {
    pub(crate) fn new(model: &'m Model) -> Self {
        let mut side = Side { entries: Vec::new(), by_id: HashMap::new(), repeated: HashMap::new() };
        side.add(&model.common.id, Thing::Model(model), 0, None, 0);
        // The model's own id is matched with the other model's whatever it is.
        side.by_id.clear();
        side.folders(&model.folders, 0);
        side
    }

    fn add(&mut self, id: &'m str, thing: Thing<'m>, container: u32, view: Option<u32>, at: usize) -> u32 {
        let me = self.entries.len() as u32;
        self.entries.push(Entry { id, thing, container, view, at: at as u32 });
        if *self.by_id.entry(id).or_insert(me) != me {
            self.repeated.entry(id).or_default().push(me);
        }
        me
    }

    fn folders(&mut self, list: &'m [Folder], container: u32) {
        for (i, f) in list.iter().enumerate() {
            let me = self.add(&f.common.id, Thing::Folder(f), container, None, i);
            for (i, item) in f.items.iter().enumerate() {
                let item_at = self.add(item.id().unwrap_or_default(), Thing::Item(item), me, None, i);
                if let Item::Diagram(d) = item {
                    self.figures(&d.children, item_at, item_at);
                }
            }
            self.folders(&f.folders, me);
        }
    }

    fn figures(&mut self, list: &'m [DiagramObject], container: u32, view: u32) {
        for (i, o) in list.iter().enumerate() {
            let me = self.add(&o.common.id, Thing::Figure(o), container, Some(view), i);
            for (i, c) in o.source_connections.iter().enumerate() {
                self.add(&c.common.id, Thing::Connection(c), me, Some(view), i);
            }
            self.figures(&o.children, me, view);
        }
    }

    fn get(&self, id: &str) -> Option<&Entry<'m>> {
        self.by_id.get(id).map(|i| &self.entries[*i as usize])
    }

    /// The n-th object with this id.
    fn nth(&self, id: &str, n: usize) -> Option<u32> {
        match n {
            0 => self.by_id.get(id).copied(),
            n => self.repeated.get(id)?.get(n - 1).copied(),
        }
    }

    fn own_name(&self, e: &Entry<'m>) -> Option<&'m str> {
        match e.thing {
            Thing::Item(Item::Other(n)) => n.attr("name"),
            t => t.common()?.name.as_deref(),
        }
    }

    /// Its name, that of the concept it shows, or the beginning of a note's text.
    pub(crate) fn name(&self, e: &Entry<'m>) -> Option<&'m str> {
        let note = || {
            let Thing::Figure(o) = e.thing else { return None };
            let line = o.common.extra_children.iter().find(|n| n.name == "content")?.text.lines().find(|l| !l.trim().is_empty())?;
            Some(line.char_indices().nth(NOTE_PART).map_or(line, |(i, _)| &line[..i]))
        };
        self.own_name(e).or_else(|| self.own_name(self.get(e.thing.shows()?)?)).or_else(note)
    }

    /// The type of what it is, or of the concept it shows.
    pub(crate) fn kind(&self, e: &Entry<'m>) -> Option<&'m str> {
        let shown = e.thing.shows().and_then(|id| self.get(id)).and_then(|c| c.thing.kind());
        shown.or(e.thing.kind())
    }

    /// The name to use for a reference to `id`: the name, else the type, else the id.
    pub(crate) fn named(&self, id: &str) -> String {
        let Some(e) = self.get(id) else { return id.to_string() };
        self.name(e).filter(|n| !n.is_empty()).or_else(|| self.kind(e)).unwrap_or(id).to_string()
    }

    pub(crate) fn path(&self, folder: u32) -> String {
        let mut names = Vec::new();
        let mut at = folder;
        while at != 0 {
            let e = &self.entries[at as usize];
            names.push(self.own_name(e).unwrap_or_default());
            at = e.container;
        }
        names.reverse();
        names.join(" / ")
    }

    /// The folder an object is in (a figure: that of its view); `None` for the model and top-level folders.
    fn folder_of(&self, e: &Entry<'m>) -> Option<u32> {
        let container = e.view.map_or(e.container, |v| self.entries[v as usize].container);
        (container != 0).then_some(container)
    }

    pub(crate) fn state(&self, e: &Entry<'m>) -> ObjectState {
        let id = |i: u32| self.entries[i as usize].id.to_string();
        ObjectState {
            name: self.name(e).map(str::to_string),
            kind: self.kind(e).map(str::to_string),
            folder: self.folder_of(e).map(id),
            view: e.view.map(id),
            shows: e.thing.shows().map(str::to_string),
            ends: e.thing.ends().map(|(a, b)| (self.named(a), self.named(b))),
        }
    }

    fn summary(&self, model: &Model) -> ComparedModel {
        let count = |sort| self.entries.iter().filter(|e| e.thing.sort() == sort).count() as u32;
        ComparedModel {
            id: model.common.id.clone(),
            name: model.common.name.clone(),
            elements: count(ComparedKind::Element),
            relationships: count(ComparedKind::Relationship),
            views: count(ComparedKind::View),
        }
    }
}

// ───────────────────────── comparing ─────────────────────────

struct Compare<'m> {
    before: Side<'m>,
    after: Side<'m>,
    /// Which entry of the other model is the same object, for each entry.
    to_before: Vec<Option<u32>>,
    to_after: Vec<Option<u32>>,
}

impl Comparison {
    /// Leave out what is only layout or order.
    pub fn only_meaning(&mut self) {
        self.changes.retain(|o| o.aspect == Aspect::Meaning);
        for o in &mut self.changes {
            o.fields.retain(|f| f.aspect == Aspect::Meaning);
        }
        let shown = |kind, change| self.changes.iter().filter(|o| o.object == kind && o.change == change).count() as u32;
        let counts: Vec<ComparedCount> = self
            .counts
            .iter()
            .map(|n| ComparedCount {
                object: n.object,
                added: n.added,
                removed: n.removed,
                changed: shown(n.object, ObjectChangeKind::Changed),
                moved: shown(n.object, ObjectChangeKind::Moved),
                looks_only: 0,
            })
            .filter(|n| n.added + n.removed + n.changed + n.moved > 0)
            .collect();
        self.counts = counts;
    }
}

/// `2 elements added, 1 view changed`.
pub fn summary(counts: &[ComparedCount]) -> String {
    let mut parts = Vec::new();
    for c in counts {
        for (n, what) in [(c.added, "added"), (c.removed, "removed"), (c.changed, "changed"), (c.moved, "moved")] {
            if n > 0 {
                parts.push(format!("{} {what}", text::count(n as usize, &word(&c.object))));
            }
        }
    }
    if parts.is_empty() {
        "no changes".into()
    } else {
        parts.join(", ")
    }
}

/// What is different from `before` to `after`. `anyway`: list the changes also of two models that
/// have (nearly) nothing in common. See the module documentation.
pub fn compare(before: &Model, after: &Model, anyway: bool) -> Comparison {
    let (b, a) = (Side::new(before), Side::new(after));
    let (mut to_before, mut to_after) = (vec![None; a.entries.len()], vec![None; b.entries.len()]);
    // The two models are the same object; the rest is matched by id.
    (to_before[0], to_after[0]) = (Some(0), Some(0));
    // Objects seen with an id that several have: the n-th is matched with the n-th.
    let mut met: HashMap<&str, usize> = HashMap::new();
    let mut shared = 0;
    for (i, e) in a.entries.iter().enumerate().skip(1) {
        let mut nth = 0;
        if a.repeated.contains_key(e.id) {
            let met = met.entry(e.id).or_default();
            nth = *met;
            *met += 1;
        }
        let Some(j) = b.nth(e.id, nth) else { continue };
        let sort = e.thing.sort();
        if b.entries[j as usize].thing.sort() != sort {
            continue;
        }
        (to_before[i], to_after[j as usize]) = (Some(j), Some(i as u32));
        shared += u32::from(matches!(sort, ComparedKind::Element | ComparedKind::Relationship | ComparedKind::View));
    }
    let (before_summary, after_summary) = (b.summary(before), a.summary(after));
    let size = |m: &ComparedModel| m.elements + m.relationships + m.views;
    let smaller = size(&before_summary).min(size(&after_summary));
    let empty = size(&before_summary) + size(&after_summary) == 0;
    let related = before.common.id == after.common.id || empty || (shared > 0 && shared.saturating_mul(RELATED_PART) >= smaller);
    let c = Compare { before: b, after: a, to_before, to_after };
    let mut out = Comparison {
        before: before_summary,
        after: after_summary,
        shared,
        related,
        counts: Vec::new(),
        folders: Vec::new(),
        views: Vec::new(),
        changes: if related || anyway { c.changes() } else { Vec::new() },
    };
    c.count(&mut out);
    out
}

/// Everything about an object that is not another object is the same.
fn same(b: Thing, a: Thing) -> bool {
    match (b, a) {
        (Thing::Model(b), Thing::Model(a)) => b.common == a.common && b.version == a.version && b.purpose == a.purpose && b.images == a.images,
        (Thing::Folder(b), Thing::Folder(a)) => b.kind == a.kind && b.common == a.common,
        (Thing::Item(Item::Diagram(b)), Thing::Item(Item::Diagram(a))) => b.viewpoint == a.viewpoint && b.common == a.common,
        (Thing::Item(b), Thing::Item(a)) => b == a,
        (Thing::Figure(b), Thing::Figure(a)) => {
            b.kind == a.kind
                && b.archimate_element == a.archimate_element
                && b.bounds == a.bounds
                && b.target_connections == a.target_connections
                && b.common == a.common
        }
        (Thing::Connection(b), Thing::Connection(a)) => b == a,
        _ => false,
    }
}

impl<'m> Compare<'m> {
    fn changes(&self) -> Vec<ObjectChange> {
        let mut out = Vec::new();
        let reordered = self.reordered();
        for (i, e) in self.after.entries.iter().enumerate() {
            match self.to_before[i] {
                Some(j) => {
                    let b = &self.before.entries[j as usize];
                    let lists = reordered.get(&(i as u32)).copied().unwrap_or_default();
                    let place = self.to_after[b.container as usize] == Some(e.container);
                    if !place || lists != [false, false] || !same(b.thing, e.thing) {
                        out.extend(self.changed(b, e, place, lists));
                    }
                }
                None if self.whole_view(&self.to_before, e) => {}
                None => out.push(self.one_sided(e, ObjectChangeKind::Added)),
            }
        }
        for (j, b) in self.before.entries.iter().enumerate() {
            if self.to_after[j].is_none() && !self.whole_view(&self.to_after, b) {
                out.push(self.one_sided(b, ObjectChangeKind::Removed));
            }
        }
        out
    }

    /// On a view that is only in this model: counted with the view.
    fn whole_view(&self, other: &[Option<u32>], e: &Entry) -> bool {
        e.view.is_some_and(|v| other[v as usize].is_none())
    }

    /// The containers whose lists (`[folders or figures, contents or connections]`) have another
    /// order: what stayed in them does not follow each other as before.
    fn reordered(&self) -> HashMap<u32, [bool; 2]> {
        let mut last: HashMap<(u32, usize), u32> = HashMap::new();
        let mut out: HashMap<u32, [bool; 2]> = HashMap::new();
        for (i, e) in self.after.entries.iter().enumerate().skip(1) {
            let Some(b) = self.to_before[i].map(|j| &self.before.entries[j as usize]) else { continue };
            // What came from elsewhere is reported as moved.
            if self.to_after[b.container as usize] != Some(e.container) {
                continue;
            }
            let list = usize::from(matches!(e.thing, Thing::Item(_) | Thing::Connection(_)));
            let seen = last.entry((e.container, list)).or_insert(b.at);
            if b.at < *seen {
                out.entry(e.container).or_default()[list] = true;
            }
            *seen = (*seen).max(b.at);
        }
        out
    }

    fn one_sided(&self, e: &Entry<'m>, change: ObjectChangeKind) -> ObjectChange {
        let added = change == ObjectChangeKind::Added;
        let side = if added { &self.after } else { &self.before };
        let mut fields = Fields::default();
        let nothing = Nothing::of(e.thing);
        let empty = Entry { id: e.id, thing: nothing.thing(), container: 0, view: None, at: 0 };
        if added {
            self.fields(&empty, e, &mut fields);
        } else {
            self.fields(e, &empty, &mut fields);
        }
        if let Some(f) = side.folder_of(e).filter(|_| e.view.is_none()) {
            let (path, id) = (Some(side.path(f)), Some(side.entries[f as usize].id));
            fields.reference(ComparedField::Folder, if added { (None, None) } else { (path.clone(), id) }, if added { (path, id) } else { (None, None) });
        }
        if let Some(p) = e.view.filter(|v| *v != e.container && matches!(e.thing, Thing::Figure(_))).map(|_| side.entries[e.container as usize].id) {
            let (name, id) = (Some(side.named(p)), Some(p));
            fields.reference(ComparedField::Parent, if added { (None, None) } else { (name.clone(), id) }, if added { (name, id) } else { (None, None) });
        }
        // Name and type are in its state; the connections that end at it are objects of their own.
        let told = |f: &FieldDifference| matches!(f.field, ComparedField::Type | ComparedField::Name | ComparedField::Stored | ComparedField::Order);
        fields.0.retain(|f| !told(f));
        ObjectChange {
            id: e.id.to_string(),
            object: e.thing.sort(),
            change,
            aspect: Aspect::Meaning,
            before: (!added).then(|| side.state(e)),
            after: added.then(|| side.state(e)),
            fields: fields.0,
        }
    }

    /// `place`: in the same container; `lists`: which of its lists have another order.
    fn changed(&self, b: &Entry<'m>, a: &Entry<'m>, place: bool, lists: [bool; 2]) -> Option<ObjectChange> {
        let mut fields = Fields::default();
        self.fields(b, a, &mut fields);
        if !place {
            self.place(b, a, &mut fields);
        }
        for (list, _) in lists.iter().enumerate().filter(|(_, changed)| **changed) {
            let key = match (a.thing.sort(), list) {
                (ComparedKind::Model, _) | (ComparedKind::Folder, 0) => "folders",
                (ComparedKind::Folder, _) => "contents",
                (_, 0) => "figures",
                _ => "connections",
            };
            let (old, new) = (self.list(&self.before, b, list), self.list(&self.after, a, list));
            // Which figure covers which is how the view looks.
            let aspect = if key == "figures" { Aspect::Layout } else { Aspect::Order };
            fields.order(key, &old, &new, aspect);
        }
        if fields.0.is_empty() {
            if self.follows_connections(b, a) {
                return None;
            }
            fields.push(ComparedField::Stored, None, None, None, Aspect::Order);
        }
        let place_only = |f: &FieldDifference| {
            matches!(f.field, ComparedField::Folder | ComparedField::View | ComparedField::Parent | ComparedField::Position) && f.aspect != Aspect::Order
        };
        Some(ObjectChange {
            id: a.id.to_string(),
            object: a.thing.sort(),
            change: if fields.0.iter().all(place_only) { ObjectChangeKind::Moved } else { ObjectChangeKind::Changed },
            aspect: fields.0.iter().map(|f| f.aspect).min().unwrap_or(Aspect::Order),
            before: Some(self.before.state(b)),
            after: Some(self.after.state(a)),
            fields: fields.0,
        })
    }

    /// The names and ids in one of a container's lists.
    fn list(&self, side: &Side<'m>, e: &Entry<'m>, list: usize) -> Vec<(&'m str, String)> {
        let name = |id: &'m str| (id, side.named(id));
        match (e.thing, list) {
            (Thing::Model(m), _) => m.folders.iter().map(|f| name(&f.common.id)).collect(),
            (Thing::Folder(f), 0) => f.folders.iter().map(|f| name(&f.common.id)).collect(),
            (Thing::Folder(f), _) => f.items.iter().map(|i| name(i.id().unwrap_or_default())).collect(),
            (Thing::Item(Item::Diagram(d)), _) => d.children.iter().map(|o| name(&o.common.id)).collect(),
            (Thing::Figure(o), 0) => o.children.iter().map(|o| name(&o.common.id)).collect(),
            (Thing::Figure(o), _) => o.source_connections.iter().map(|c| name(&c.common.id)).collect(),
            _ => Vec::new(),
        }
    }

    /// Nothing differs but the lists of incoming connections, and only by connections that came, went
    /// or have another end: those are reported themselves.
    fn follows_connections(&self, b: &Entry, a: &Entry) -> bool {
        match (b.thing, a.thing) {
            (Thing::Figure(x), Thing::Figure(y)) => x.common == y.common && x.kind == y.kind && x.target_connections != y.target_connections,
            (Thing::Connection(x), Thing::Connection(y)) => {
                x.common == y.common && x.kind == y.kind && x.bendpoints == y.bendpoints && x.target_connections != y.target_connections
            }
            _ => false,
        }
    }

    /// The incoming connections without those that are reported themselves.
    fn steady(&self, ids: &'m [String]) -> Vec<&'m str> {
        let connection = |side: &Side<'m>, id: &str| match side.get(id).map(|e| e.thing) {
            Some(Thing::Connection(c)) => Some(c.target.as_str()),
            _ => None,
        };
        let steady = |id: &&str| match (connection(&self.before, id), connection(&self.after, id)) {
            (Some(b), Some(a)) => b == a,
            (None, None) => true,
            _ => false,
        };
        ids.iter().map(String::as_str).filter(steady).collect()
    }

    fn incoming(&self, b: &'m [String], a: &'m [String], out: &mut Fields) {
        if b == a {
            return;
        }
        let (b, a) = (self.steady(b), self.steady(a));
        if b != a {
            let named = |side: &Side<'m>, ids: &[&'m str]| ids.iter().map(|id| (*id, side.named(id))).collect::<Vec<_>>();
            out.order("incoming", &named(&self.before, &b), &named(&self.after, &a), Aspect::Order);
        }
    }

    /// Another container.
    fn place(&self, b: &Entry<'m>, a: &Entry<'m>, out: &mut Fields) {
        let (from, to) = (&self.before.entries[b.container as usize], &self.after.entries[a.container as usize]);
        match a.thing {
            Thing::Folder(_) | Thing::Item(_) => {
                let place = |side: &Side<'m>, e: &Entry<'m>, i: u32| (Some(side.path(i)), Some(e.id));
                out.reference(ComparedField::Folder, place(&self.before, from, b.container), place(&self.after, to, a.container));
            }
            _ => {
                let view = |side: &Side<'m>, e: &Entry<'m>| e.view.map(|v| side.entries[v as usize].id);
                let (old, new) = (view(&self.before, b), view(&self.after, a));
                let moved = b.view.and_then(|v| self.to_after[v as usize]) != a.view;
                if moved {
                    out.reference(ComparedField::View, (old.map(|v| self.before.named(v)), old), (new.map(|v| self.after.named(v)), new));
                }
                // A connection is stored with its source: another source is told as such.
                let told = match (b.thing, a.thing) {
                    (Thing::Connection(x), Thing::Connection(y)) => moved || x.source != y.source,
                    _ => moved && from.thing.sort() == ComparedKind::View && to.thing.sort() == ComparedKind::View,
                };
                if !told {
                    let parent = |side: &Side<'m>, e: &Entry<'m>| match e.thing {
                        Thing::Figure(_) => (Some(side.named(e.id)), Some(e.id)),
                        _ => (None, None),
                    };
                    out.reference(ComparedField::Parent, parent(&self.before, from), parent(&self.after, to));
                }
            }
        }
    }

    /// The differences in the object's own data, for two objects of the same sort.
    fn fields(&self, b: &Entry<'m>, a: &Entry<'m>, out: &mut Fields) {
        let sort = a.thing.sort();
        if b.thing.kind() != a.thing.kind() {
            out.text(ComparedField::Type, b.thing.kind(), a.thing.kind());
        }
        if let (Some(bc), Some(ac)) = (b.thing.common(), a.thing.common()) {
            out.text(ComparedField::Name, bc.name.as_deref(), ac.name.as_deref());
        }
        match (b.thing, a.thing) {
            (Thing::Model(x), Thing::Model(y)) => {
                out.text(ComparedField::Id, Some(&x.common.id), Some(&y.common.id));
                out.text(ComparedField::Purpose, x.purpose.as_deref(), y.purpose.as_deref());
                out.text(ComparedField::Version, x.version.as_deref(), y.version.as_deref());
                let size = |m: &Model, path: &String| m.images.get(path).map(|i| i.len().to_string());
                for path in x.images.keys().chain(y.images.keys()).collect::<BTreeSet<_>>() {
                    if x.images.get(path) != y.images.get(path) {
                        out.push(ComparedField::Image, Some(path.clone()), size(x, path), size(y, path), Aspect::Meaning);
                    }
                }
            }
            (Thing::Item(Item::Diagram(x)), Thing::Item(Item::Diagram(y))) => {
                out.text(ComparedField::Viewpoint, x.viewpoint.as_deref(), y.viewpoint.as_deref());
            }
            (Thing::Item(Item::Other(x)), Thing::Item(Item::Other(y))) if x != y => {
                let text = |n: &Node| (!n.name.is_empty()).then(|| xml::fragment(n));
                out.push(ComparedField::Other, Some(y.name.clone()).filter(|n| !n.is_empty()).or(Some(x.name.clone())), text(x), text(y), Aspect::Meaning);
            }
            (Thing::Figure(x), Thing::Figure(y)) => {
                self.refers(ComparedField::Shows, x.archimate_element.as_deref(), y.archimate_element.as_deref(), out);
                let place = |b: &Option<Bounds>| b.map(|b| format!("{}, {}", b.x, b.y));
                let size = |b: &Option<Bounds>| b.map(|b| format!("{} × {}", b.width, b.height));
                for (field, old, new) in
                    [(ComparedField::Position, place(&x.bounds), place(&y.bounds)), (ComparedField::Size, size(&x.bounds), size(&y.bounds))]
                {
                    if old != new {
                        out.push(field, None, old, new, Aspect::Layout);
                    }
                }
                self.incoming(&x.target_connections, &y.target_connections, out);
            }
            (Thing::Connection(x), Thing::Connection(y)) => {
                self.refers(ComparedField::Shows, x.archimate_relationship.as_deref(), y.archimate_relationship.as_deref(), out);
                if x.bendpoints != y.bendpoints {
                    let text = |list: &[Bendpoint]| {
                        let one = |b: &Bendpoint| format!("{}, {} | {}, {}", b.start_x, b.start_y, b.end_x, b.end_y);
                        (!list.is_empty()).then(|| list.iter().map(one).collect::<Vec<_>>().join("\n"))
                    };
                    out.push(ComparedField::Bendpoints, None, text(&x.bendpoints), text(&y.bendpoints), Aspect::Layout);
                }
                self.incoming(&x.target_connections, &y.target_connections, out);
            }
            _ => {}
        }
        if b.thing.ends() != a.thing.ends() {
            let (old, new) = (b.thing.ends(), a.thing.ends());
            let end = |ends: Option<(&'m str, &'m str)>, source: bool| ends.map(|(s, t)| if source { s } else { t }).filter(|id| !id.is_empty());
            self.refers(ComparedField::Source, end(old, true), end(new, true), out);
            self.refers(ComparedField::Target, end(old, false), end(new, false), out);
        }
        if let (Some(bc), Some(ac)) = (b.thing.common(), a.thing.common()) {
            self.common(sort, a.thing.kind().or(b.thing.kind()), bc, ac, out);
        }
    }

    fn refers(&self, field: ComparedField, b: Option<&'m str>, a: Option<&'m str>, out: &mut Fields) {
        if b != a {
            out.reference(field, (b.map(|id| self.before.named(id)), b), (a.map(|id| self.after.named(id)), a));
        }
    }

    /// Documentation, properties and what is kept as it is in the file.
    fn common(&self, sort: ComparedKind, kind: Option<&str>, b: &'m Common, a: &'m Common, out: &mut Fields) {
        out.text(ComparedField::Documentation, b.documentation.as_deref(), a.documentation.as_deref());
        if b.properties != a.properties {
            let list = |c: &'m Common| -> Vec<(&'m str, &'m str)> {
                c.properties.iter().map(|p| (p.key.as_deref().unwrap_or_default(), p.value.as_deref().unwrap_or_default())).collect()
            };
            let (old, new) = (list(b), list(a));
            let found = out.0.len();
            for (key, old, new) in keyed(&old, &new) {
                out.push(ComparedField::Property, Some(key.to_string()), old.map(str::to_string), new.map(str::to_string), Aspect::Meaning);
            }
            if out.0.len() == found && old != new {
                let named = |list: &[(&'m str, &'m str)]| list.iter().map(|(k, _)| (*k, k.to_string())).collect::<Vec<_>>();
                out.order("properties", &named(&old), &named(&new), Aspect::Order);
            }
        }
        // A picture is what an image figure shows; elsewhere it is decoration.
        let looks = |key: &str| {
            matches!(sort, ComparedKind::Figure | ComparedKind::Connection | ComparedKind::View)
                && LOOKS.contains(&key)
                && !(key == "imagePath" && kind == Some("DiagramModelImage"))
        };
        let aspect = |key: &str| if looks(key) { Aspect::Layout } else { Aspect::Meaning };
        if b.extra_attrs != a.extra_attrs {
            let list = |c: &'m Common| -> Vec<(&'m str, &'m str)> { c.extra_attrs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect() };
            for (key, old, new) in keyed(&list(b), &list(a)) {
                match key {
                    "profiles" => {
                        let names = |side: &Side<'m>, ids: Option<&str>| ids.map(|ids| side.specializations(ids));
                        out.reference(ComparedField::Specialization, (names(&self.before, old), old), (names(&self.after, new), new));
                    }
                    "model" if sort == ComparedKind::Figure => self.refers(ComparedField::Shows, old, new, out),
                    key if key.starts_with("xmlns") => out.push(ComparedField::Stored, None, None, None, Aspect::Order),
                    key => out.push(ComparedField::Attribute, Some(key.to_string()), old.map(str::to_string), new.map(str::to_string), aspect(key)),
                }
            }
        }
        if b.extra_children != a.extra_children {
            self.children(sort, &b.extra_children, &a.extra_children, &aspect, out);
        }
    }

    /// Kept child elements: features, a note's text, the model's specializations, anything else.
    fn children(&self, sort: ComparedKind, b: &'m [Node], a: &'m [Node], aspect: &dyn Fn(&str) -> Aspect, out: &mut Fields) {
        let key = |n: &'m Node| -> (&'m str, &'m str) {
            match n.name.as_str() {
                "feature" => ("feature", n.attr("name").unwrap_or_default()),
                "profile" if sort == ComparedKind::Model => ("profile", n.attr("id").unwrap_or_default()),
                name => (name, ""),
            }
        };
        let list = |l: &'m [Node]| l.iter().map(|n| (key(n), n)).collect::<Vec<_>>();
        for ((name, key), old, new) in keyed(&list(b), &list(a)) {
            let one = new.or(old).expect("one of the two");
            // Text says it only when nothing else in the element differs.
            let plain = |n: Option<&Node>| n.is_none_or(|n| n.children.is_empty() && n.attrs.is_empty());
            match name {
                "content" if plain(old) && plain(new) => out.text(ComparedField::Text, old.map(|n| n.text.as_str()), new.map(|n| n.text.as_str())),
                "feature" if [old, new].into_iter().flatten().all(|n| n.children.is_empty() && n.text.is_empty() && n.attrs.len() == 2) => {
                    let value = |n: Option<&Node>| n.map(|n| n.attr("value").unwrap_or_default().to_string());
                    let (old, new) = (value(old), value(new));
                    if old != new {
                        out.push(ComparedField::Feature, Some(key.to_string()), old, new, aspect(key));
                    }
                }
                "profile" if sort == ComparedKind::Model => {
                    let text = |n: Option<&Node>| n.map(specialization);
                    out.push(ComparedField::Specialization, one.attr("name").map(str::to_string), text(old), text(new), Aspect::Meaning);
                }
                _ => out.push(ComparedField::Other, Some(name.to_string()), old.map(xml::fragment), new.map(xml::fragment), Aspect::Meaning),
            }
        }
    }

    // ───────────────────────── the summary ─────────────────────────

    /// The counts, and the folders and views the changes are in.
    fn count(&self, out: &mut Comparison) {
        let mut counts: std::collections::BTreeMap<ComparedKind, ComparedCount> = Default::default();
        let mut views: HashMap<&str, [u32; 4]> = HashMap::new();
        let mut folders: std::collections::HashSet<&str> = Default::default();
        for c in &out.changes {
            let n = counts.entry(c.object).or_insert(ComparedCount { object: c.object, added: 0, removed: 0, changed: 0, moved: 0, looks_only: 0 });
            let slot = match c.change {
                ObjectChangeKind::Added => &mut n.added,
                ObjectChangeKind::Removed => &mut n.removed,
                ObjectChangeKind::Changed => &mut n.changed,
                ObjectChangeKind::Moved => &mut n.moved,
            };
            *slot += 1;
            n.looks_only += u32::from(c.aspect != Aspect::Meaning);
            let views_of = [c.before.as_ref(), c.after.as_ref()].into_iter().flatten().filter_map(|s| s.view.as_deref()).collect::<BTreeSet<_>>();
            for v in views_of {
                views.entry(v).or_default()[c.change as usize] += 1;
            }
            if c.object == ComparedKind::View {
                views.entry(&c.id).or_default();
            }
            let place = c.after.as_ref().or(c.before.as_ref());
            folders.extend(place.and_then(|s| s.folder.as_deref()));
            if c.object == ComparedKind::Folder {
                folders.insert(&c.id);
            }
        }
        // Whole views: what is on them.
        for (side, other, slot) in [(&self.after, &self.to_before, 0), (&self.before, &self.to_after, 1)] {
            if out.changes.is_empty() {
                break;
            }
            for (i, e) in side.entries.iter().enumerate() {
                if other[i].is_none() && self.whole_view(other, e) {
                    let view = side.entries[e.view.expect("on a view") as usize].id;
                    views.entry(view).or_default()[slot] += 1;
                }
            }
        }
        // Now's places first; what is gone stays under the folder it was in.
        let mut listed = std::collections::HashSet::new();
        let mut shown: std::collections::HashSet<&str> = Default::default();
        let mut view_rows = Vec::new();
        for (side, other) in [(&self.after, None), (&self.before, Some(&self.to_after))] {
            for (i, e) in side.entries.iter().enumerate() {
                if e.thing.sort() != ComparedKind::View || other.is_some_and(|o: &Vec<Option<u32>>| o[i].is_some()) {
                    continue;
                }
                let Some(n) = views.get(e.id).filter(|_| listed.insert(e.id)) else { continue };
                let folder = side.folder_of(e).map(|f| side.entries[f as usize].id);
                folders.extend(folder);
                let here = |m: &Side| m.get(e.id).is_some_and(|x| x.thing.sort() == ComparedKind::View);
                view_rows.push(ComparedView {
                    id: e.id.to_string(),
                    name: side.name(e).map(str::to_string),
                    folder: folder.map(str::to_string),
                    in_before: here(&self.before),
                    in_after: here(&self.after),
                    added: n[0],
                    removed: n[1],
                    changed: n[2],
                    moved: n[3],
                });
            }
        }
        // Every folder above one that is shown.
        for id in folders.iter().copied().collect::<Vec<_>>() {
            let mut at = Some(id);
            while let Some(id) = at.filter(|id| shown.insert(*id)) {
                at = self.folder(id).and_then(|(side, e)| side.folder_of(e).map(|f| side.entries[f as usize].id));
            }
        }
        let mut folder_rows = Vec::new();
        for (side, gone) in [(&self.after, false), (&self.before, true)] {
            for e in side.entries.iter().filter(|e| e.thing.sort() == ComparedKind::Folder && shown.contains(e.id)) {
                if gone && self.after.get(e.id).is_some_and(|x| x.thing.sort() == ComparedKind::Folder) {
                    continue;
                }
                let parent = side.folder_of(e).map(|f| side.entries[f as usize].id.to_string());
                folder_rows.push(ComparedFolder { id: e.id.to_string(), name: side.own_name(e).map(str::to_string), parent });
            }
        }
        drop((views, folders, shown, listed));
        out.counts = counts.into_values().collect();
        out.views = view_rows;
        out.folders = folder_rows;
    }

    /// A folder in the model now, else in the one before.
    fn folder(&self, id: &str) -> Option<(&Side<'m>, &Entry<'m>)> {
        [&self.after, &self.before].into_iter().find_map(|side| side.get(id).filter(|e| e.thing.sort() == ComparedKind::Folder).map(|e| (side, e)))
    }
}

impl<'m> Side<'m> {
    /// The names of specializations by their ids (a concept's `profiles`).
    pub(crate) fn specializations(&self, ids: &str) -> String {
        let Thing::Model(m) = self.entries[0].thing else { return ids.to_string() };
        let name = |id: &str| m.common.extra_children.iter().find(|n| n.name == "profile" && n.attr("id") == Some(id)).and_then(|n| n.attr("name"));
        ids.split_whitespace().map(|id| name(id).unwrap_or(id)).collect::<Vec<_>>().join(", ")
    }
}

/// A specialization of the model as text: its name, concept type and image, and what else it has.
pub(crate) fn specialization(n: &Node) -> String {
    let mut parts = vec![n.attr("name").unwrap_or_default().to_string()];
    parts.extend(n.attr("conceptType").map(|t| format!("({t})")));
    parts.extend(n.attr("imagePath").map(|p| format!("[{p}]")));
    let rest = n.attrs.iter().filter(|(k, _)| !matches!(k.as_str(), "id" | "name" | "conceptType" | "imagePath"));
    parts.extend(rest.map(|(k, v)| format!("{k}={v}")));
    parts.join(" ")
}

/// Entries with a key that differ, first those of `b`: the n-th with a key before is the n-th with it
/// after. What only stands in another order does not differ.
fn keyed<K: Copy + Eq + std::hash::Hash, V: Copy + PartialEq>(b: &[(K, V)], a: &[(K, V)]) -> Vec<(K, Option<V>, Option<V>)> {
    let mut places: HashMap<K, std::collections::VecDeque<usize>> = HashMap::new();
    for (i, (k, _)) in a.iter().enumerate() {
        places.entry(*k).or_default().push_back(i);
    }
    let mut taken = vec![false; a.len()];
    let mut out = Vec::new();
    for (k, old) in b {
        let new = places.get_mut(k).and_then(|p| p.pop_front()).map(|i| {
            taken[i] = true;
            a[i].1
        });
        if new != Some(*old) {
            out.push((*k, Some(*old), new));
        }
    }
    out.extend(a.iter().zip(taken).filter(|(_, taken)| !taken).map(|((k, v), _)| (*k, None, Some(*v))));
    out
}

/// The differences collected for one object.
#[derive(Default)]
struct Fields(Vec<FieldDifference>);

type Named<'a> = (Option<String>, Option<&'a str>);

impl Fields {
    fn push(&mut self, field: ComparedField, key: Option<String>, before: Option<String>, after: Option<String>, aspect: Aspect) {
        self.0.push(FieldDifference { field, key, before, after, before_id: None, after_id: None, aspect });
    }

    /// A plain text; nothing when it is the same.
    fn text(&mut self, field: ComparedField, before: Option<&str>, after: Option<&str>) {
        if before != after {
            self.push(field, None, before.map(str::to_string), after.map(str::to_string), Aspect::Meaning);
        }
    }

    fn reference(&mut self, field: ComparedField, (before, before_id): Named, (after, after_id): Named) {
        let aspect = if field == ComparedField::Parent { Aspect::Layout } else { Aspect::Meaning };
        let id = |id: Option<&str>| id.map(str::to_string);
        self.0.push(FieldDifference { field, key: None, before, after, before_id: id(before_id), after_id: id(after_id), aspect });
    }

    /// Two orders of one list, without what is the same at its beginning and end.
    fn order(&mut self, key: &str, b: &[(&str, String)], a: &[(&str, String)], aspect: Aspect) {
        let same = |(x, y): &(&(&str, String), &(&str, String))| x.0 == y.0;
        let start = b.iter().zip(a).take_while(same).count();
        let end = b[start..].iter().rev().zip(a[start..].iter().rev()).take_while(same).count();
        let text = |list: &[(&str, String)]| {
            let part = &list[start..list.len() - end];
            let mut names: Vec<&str> = part.iter().take(ORDER_NAMES).map(|(_, n)| n.as_str()).collect();
            if part.len() > ORDER_NAMES {
                names.push("…");
            }
            Some(names.join(", "))
        };
        self.push(ComparedField::Order, Some(key.to_string()), text(b), text(a), aspect);
    }
}

/// An empty object of the same sort, to list what an added or removed one has.
enum Nothing {
    Model(Box<Model>),
    Folder(Folder),
    Item(Item),
    Figure(Box<DiagramObject>),
    Connection(Connection),
}

impl Nothing {
    fn of(thing: Thing) -> Self {
        match thing {
            Thing::Model(_) => Nothing::Model(Box::default()),
            Thing::Folder(_) => Nothing::Folder(Folder::default()),
            Thing::Item(Item::Element(_)) => Nothing::Item(Item::Element(Box::default())),
            Thing::Item(Item::Relationship(_)) => Nothing::Item(Item::Relationship(Box::default())),
            Thing::Item(Item::Diagram(_)) => Nothing::Item(Item::Diagram(Box::default())),
            Thing::Item(Item::Other(_)) => Nothing::Item(Item::Other(Box::default())),
            Thing::Figure(_) => Nothing::Figure(Box::default()),
            Thing::Connection(_) => Nothing::Connection(Connection::default()),
        }
    }

    fn thing(&self) -> Thing<'_> {
        match self {
            Nothing::Model(m) => Thing::Model(m),
            Nothing::Folder(f) => Thing::Folder(f),
            Nothing::Item(i) => Thing::Item(i),
            Nothing::Figure(o) => Thing::Figure(o),
            Nothing::Connection(c) => Thing::Connection(c),
        }
    }
}
