//! Archi's Model Importer ("Import Model…"): merge another model into this one.
//! Specification: knowledge/archi-internals/model-importer.md. Oracle:
//! tests/fixtures/exchange/merge-*.archimate (Archi's model importer CLI).
//!
//! Archi builds one compound command while walking the imported model and then executes it; here
//! the walk changes a copy of the target directly, in the same order, and the caller applies the
//! result as one undo step ("Import Model"). The copy is a [`Tree`]: every object is found by id
//! and moved at once, so the time grows with the size of the models, not with its square.
//!
//! The import with a review ([`crate::import_review`]) runs the same code with [`Choices`]: what the
//! user rejected is passed over, and what cannot be imported is left out and told instead of
//! ending the import. Without choices the result is exactly Archi's.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use serde::Serialize;

use crate::catalog;
use crate::compare::{ComparedField, ComparedKind};
use crate::ids::{self, Keep};
use crate::import_review::{ConflictKind, ConflictOutcome, ImportConflict};
use crate::model::*;
use crate::xml::Node;

mod check;
mod tree;
mod views;

pub(crate) use check::Invalid;
use tree::{Known, Tree};

#[derive(Debug, Clone, Copy, Default)]
pub struct ImportOptions {
    /// Overwrite existing objects (concepts, user folders, views, profiles) and move them to the
    /// imported folder.
    pub update: bool,
    /// Also overwrite the model itself and the top-level folders; implies `update`.
    pub update_all: bool,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize)]
pub enum ImportError {
    /// `ImportException`: same id, different class.
    #[error("Found object with same id but different class: {0}")]
    ClassMismatch(String),
    #[error("Target parent folder was null")]
    MissingParentFolder,
    #[error("Could not find concept in target: {0}")]
    MissingConcept(String),
    /// A shared model did not take the result (not from Archi): too large for its server.
    #[error("{0}")]
    Refused(#[from] crate::edit::EditError),
}

/// `StatusMessage`: `[Info]` / `[Warn]` + text, in Archi's wording.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub warn: bool,
    pub text: String,
}

impl Status {
    pub fn message(&self) -> String {
        format!("{} {}", if self.warn { "[Warn]" } else { "[Info]" }, self.text)
    }
}

/// What a review decided about an import, by the ids the objects have in the result. The default is
/// Archi's import: everything, or an error.
#[derive(Debug, Clone, Default)]
pub(crate) struct Choices {
    /// Leave out what cannot be imported and tell it as a conflict, instead of an error.
    pub lenient: bool,
    /// Not imported at all: a new object is not added, an existing one stays as it is.
    pub objects: HashSet<String>,
    /// Fields that stay as they are (of a new object: that it does not get), with the key.
    pub fields: HashMap<String, HashSet<(ComparedField, Option<String>)>>,
    /// Existing views that keep their figures and connections.
    pub drawings: HashSet<String>,
}

impl Choices {
    fn rejects(&self, id: &str) -> bool {
        self.objects.contains(id)
    }

    fn keeps(&self, id: &str, field: ComparedField, key: Option<&str>) -> bool {
        self.fields.get(id).is_some_and(|f| f.contains(&(field, key.map(str::to_string))))
    }
}

/// What an import came to.
pub(crate) struct Imported {
    pub model: Model,
    pub status: Vec<Status>,
    /// What was left out or changed on the way (only with lenient [`Choices`]).
    pub conflicts: Vec<ImportConflict>,
    /// Relationships it added or gave other ends that Archi's rules do not allow as they are now
    /// (only looked for with lenient choices).
    pub invalid: Vec<Invalid>,
    /// Every relationship it added (`true`) or gave other ends.
    pub related: Vec<(String, bool)>,
}

/// The concept/view label Archi shows: the name, or the type's default name when blank.
fn label(name: &Option<String>, kind: &str) -> String {
    match name.as_deref() {
        Some(n) if !n.trim().is_empty() => n.to_string(),
        _ => {
            let mut out = String::new();
            for (i, c) in kind.trim_end_matches("Relationship").chars().enumerate() {
                if i > 0 && c.is_uppercase() {
                    out.push(' ');
                }
                out.push(c);
            }
            if kind.ends_with("Relationship") {
                out.push_str(" relation");
            }
            out
        }
    }
}

pub(crate) fn item_kind(item: &Item) -> &str {
    match item {
        Item::Element(e) => &e.kind,
        Item::Relationship(r) => &r.kind,
        Item::Diagram(_) => "ArchimateDiagramModel",
        Item::Other(n) => n.attr("xsi:type").unwrap_or(""),
    }
}

pub(crate) fn item_common(item: &Item) -> Option<&Common> {
    match item {
        Item::Element(e) => Some(&e.common),
        Item::Relationship(r) => Some(&r.common),
        Item::Diagram(d) => Some(&d.common),
        Item::Other(_) => None,
    }
}

pub(crate) fn item_common_mut(item: &mut Item) -> Option<&mut Common> {
    match item {
        Item::Element(e) => Some(&mut e.common),
        Item::Relationship(r) => Some(&mut r.common),
        Item::Diagram(d) => Some(&mut d.common),
        Item::Other(_) => None,
    }
}

/// The type of the top-level folder an item belongs into, going by its own type.
fn own_folder(item: &Item) -> &'static str {
    match item {
        Item::Element(e) => catalog::element_type(&e.kind).map_or("other", |t| t.folder),
        Item::Relationship(_) => catalog::FOLDER_RELATIONS,
        Item::Diagram(_) | Item::Other(_) => catalog::FOLDER_DIAGRAMS,
    }
}

/// An id made from `parts` that `taken` does not know. The same parts give the same id, so a plan
/// and its application agree.
pub(crate) fn derived_id(parts: &[&str], taken: impl Fn(&str) -> bool) -> String {
    let half = |n: u8, salt: u32| {
        let mut h = std::hash::DefaultHasher::new();
        (n, salt, parts).hash(&mut h);
        h.finish()
    };
    let mut ids = (0..).map(|salt| format!("id-{:016x}{:016x}", half(0, salt), half(1, salt)));
    ids.find(|id| !taken(id)).expect("a free id")
}

/// `theirs`, but entries whose key `kept` says yes to are as in `ours`: the n-th with a key stands
/// for the n-th. `reordered`: take over the order, too.
fn merge_entries<T: Clone>(ours: &[T], theirs: &[T], key: impl Fn(&T) -> &str, kept: impl Fn(&str) -> bool, reordered: bool) -> Vec<T> {
    if reordered && !ours.iter().chain(theirs).any(|t| kept(key(t))) {
        return theirs.to_vec();
    }
    let mut places: HashMap<&str, std::collections::VecDeque<usize>> = HashMap::new();
    for (i, t) in theirs.iter().enumerate() {
        places.entry(key(t)).or_default().push_back(i);
    }
    let mut taken = vec![false; theirs.len()];
    let mut out = Vec::with_capacity(ours.len().max(theirs.len()));
    for t in ours {
        if kept(key(t)) {
            out.push(t.clone());
        } else if let Some(i) = places.get_mut(key(t)).and_then(|p| p.pop_front()) {
            taken[i] = true;
            out.push(theirs[i].clone());
        }
    }
    out.extend(theirs.iter().zip(taken).filter(|(t, taken)| !taken && !kept(key(t))).map(|(t, _)| t.clone()));
    out
}

fn merge_properties(target: &mut Vec<Property>, imported: &[Property], kept: &impl Fn(ComparedField, Option<&str>) -> bool) {
    let in_order = !kept(ComparedField::Order, Some("properties"));
    *target = merge_entries(target, imported, |p| p.key.as_deref().unwrap_or_default(), |k| kept(ComparedField::Property, Some(k)), in_order);
}

/// `updateObject` for concepts, views, folders: attributes (name, documentation, all stored
/// attributes except references), properties and features replaced by the imported ones, but for the
/// fields `kept` says yes to.
fn update_common(target: &mut Common, imported: &Common, kept: impl Fn(ComparedField, Option<&str>) -> bool) {
    use ComparedField as F;
    if !kept(F::Name, None) {
        target.name = imported.name.clone();
    }
    if !kept(F::Documentation, None) {
        target.documentation = imported.documentation.clone();
    }
    merge_properties(&mut target.properties, &imported.properties, &kept);
    // Attributes stay in their order: it says nothing.
    let theirs: Vec<(String, String)> = imported.extra_attrs.iter().filter(|(k, _)| k != "profiles").cloned().collect();
    target.extra_attrs = merge_entries(&target.extra_attrs, &theirs, |(k, _)| k, |k| k == "profiles" || kept(F::Attribute, Some(k)), false);
    let (ours, rest): (Vec<Node>, Vec<Node>) = target.extra_children.drain(..).partition(|n| n.name == "feature");
    let theirs: Vec<Node> = imported.extra_children.iter().filter(|n| n.name == "feature").cloned().collect();
    target.extra_children = merge_entries(&ours, &theirs, |n| n.attr("name").unwrap_or_default(), |k| kept(F::Feature, Some(k)), true);
    target.extra_children.extend(rest);
}

fn profiles(model: &Model) -> impl Iterator<Item = &Node> {
    model.common.extra_children.iter().filter(|n| n.name == "profile")
}

fn profile_id(n: &Node) -> &str {
    n.attr("id").unwrap_or_default()
}

/// Profile key: concept type + lower-case name.
fn profile_key(n: &Node) -> (String, String) {
    (n.attr("conceptType").unwrap_or("").to_string(), n.attr("name").unwrap_or("").to_lowercase())
}

/// Set the specializations of a concept, in the place the attribute has.
fn set_profiles(c: &mut Common, ids: String) {
    match c.extra_attrs.iter_mut().find(|(k, _)| k == "profiles") {
        Some(_) if ids.is_empty() => c.extra_attrs.retain(|(k, _)| k != "profiles"),
        Some((_, v)) => *v = ids,
        None if ids.is_empty() => {}
        None => c.extra_attrs.push(("profiles".into(), ids)),
    }
}

/// A folder of the imported model.
#[derive(Clone, Copy)]
struct SourceFolder<'a> {
    folder: &'a Folder,
    /// Where the folder around it is in the list; `None`: a top-level folder.
    parent: Option<usize>,
    /// The top-level folder it is in (or is).
    top: &'a Folder,
}

enum Visit<'a> {
    Folder(usize),
    /// In the folder at this place.
    Item(usize, &'a Item),
}

/// The imported model as the walk needs it.
struct Source<'a> {
    folders: Vec<SourceFolder<'a>>,
    items: HashMap<&'a str, (usize, &'a Item)>,
    /// `eAllContents` order: each folder, then its sub-folders (whole subtrees), then its own items.
    visits: Vec<Visit<'a>>,
}

impl<'a> Source<'a> {
    fn new(model: &'a Model) -> Self {
        let mut s = Source { folders: Vec::new(), items: HashMap::new(), visits: Vec::new() };
        for top in &model.folders {
            s.add(top, None, top);
        }
        s
    }

    fn add(&mut self, folder: &'a Folder, parent: Option<usize>, top: &'a Folder) {
        let me = self.folders.len();
        self.folders.push(SourceFolder { folder, parent, top });
        self.visits.push(Visit::Folder(me));
        for sub in &folder.folders {
            self.add(sub, Some(me), top);
        }
        for item in &folder.items {
            self.visits.push(Visit::Item(me, item));
            if let Some(id) = item.id() {
                self.items.entry(id).or_insert((me, item));
            }
        }
    }

    fn name(&self, id: &str) -> Option<String> {
        self.items.get(id).and_then(|(_, i)| item_common(i)?.name.clone())
    }
}

fn is_concept(item: &Item) -> bool {
    matches!(item, Item::Element(_) | Item::Relationship(_))
}

struct Importer<'a> {
    tree: Tree<'a>,
    /// How many items the target had: those behind them are new.
    old_items: usize,
    imported: &'a Model,
    source: Source<'a>,
    opts: ImportOptions,
    choices: &'a Choices,
    status: Vec<Status>,
    conflicts: Vec<ImportConflict>,
    /// New concepts and views that do not come in: rejected, impossible, or in need of one of those
    /// (lenient only).
    missing: HashSet<&'a str>,
    /// Imported folders that do not come in, by their places in the source.
    passed_over: HashSet<usize>,
    /// Concepts that were added or updated: their profile links follow the imported ones.
    relink_profiles: Vec<&'a str>,
    /// Concepts already imported in this run (relationship ends are imported early).
    done: HashSet<&'a str>,
    /// The ends existing relationships had, where they may have others now.
    ends_before: HashMap<u32, (String, String)>,
    /// Views that got new contents.
    redrawn: HashSet<u32>,
    /// The path an image has in the target, by its bytes, and the imported paths dealt with.
    image_paths: HashMap<&'a [u8], String>,
    copied_images: HashMap<&'a str, String>,
}

pub fn import_model(target: &Model, imported: &Model, opts: ImportOptions) -> Result<(Model, Vec<Status>), ImportError> {
    let imported = with_own_figure_ids(target, imported);
    let mut out = run_import(target, &imported, opts, &Choices::default())?;
    // Two sound models can use one id for different kinds of objects. What was there keeps it.
    ids::repair(&mut out.model, Keep::First);
    Ok((out.model, out.status))
}

/// See the module documentation. `imported` went through [`with_own_figure_ids`].
pub(crate) fn run_import(target: &Model, imported: &Model, opts: ImportOptions, choices: &Choices) -> Result<Imported, ImportError> {
    let tree = Tree::new(target);
    let mut im = Importer {
        old_items: tree.items.len(),
        tree,
        imported,
        source: Source::new(imported),
        opts: ImportOptions { update: opts.update || opts.update_all, ..opts },
        choices,
        status: Vec::new(),
        conflicts: Vec::new(),
        missing: HashSet::new(),
        passed_over: HashSet::new(),
        relink_profiles: Vec::new(),
        done: HashSet::new(),
        ends_before: HashMap::new(),
        redrawn: HashSet::new(),
        image_paths: target.images.iter().rev().map(|(p, b)| (b.as_slice(), p.clone())).collect(),
        copied_images: HashMap::new(),
    };
    im.run()?;
    let related = im.related();
    let invalid = if choices.lenient { check::invalid(&im.tree, &related) } else { Vec::new() };
    let related = related.into_iter().map(|(r, new)| (im.tree.items[r as usize].id().to_string(), new)).collect();
    Ok(Imported { model: im.tree.into_model(), status: im.status, conflicts: im.conflicts, invalid, related })
}

/// `imported` with new ids for the figures and connections whose id is used elsewhere: by another
/// object of its own, or in the target outside the view that gets these contents. Else two objects
/// would have one id.
pub(crate) fn with_own_figure_ids<'m>(target: &Model, imported: &'m Model) -> Cow<'m, Model> {
    fn drawn<'m>(d: &'m Diagram, f: &mut dyn FnMut(&'m str)) {
        crate::edit::walk_objects(&d.children, &mut |o| {
            f(&o.common.id);
            o.source_connections.iter().for_each(|c| f(&c.common.id));
        });
    }
    let mut used: HashSet<&str> = HashSet::from([target.common.id.as_str()]);
    for f in target.all_folders().into_iter().chain(imported.all_folders()) {
        used.insert(&f.common.id);
        used.extend(f.items.iter().filter_map(Item::id));
    }
    let mut view_of: HashMap<&str, &str> = HashMap::new();
    for d in target.diagrams() {
        drawn(d, &mut |id| {
            view_of.insert(id, &d.common.id);
        });
    }
    // Per view and id the new ids of the objects with it, in order.
    let mut fresh: HashMap<(String, String), Vec<Option<String>>> = HashMap::new();
    let mut made: HashSet<String> = HashSet::new();
    let mut first_in: HashMap<&str, &str> = HashMap::new();
    for d in imported.diagrams() {
        let view = d.common.id.as_str();
        drawn(d, &mut |id| {
            if !id.is_empty() && view_of.get(id).is_none_or(|v| *v == view) && used.insert(id) {
                first_in.insert(id, view);
                return;
            }
            let ids = fresh.entry((view.to_string(), id.to_string())).or_default();
            if ids.is_empty() && first_in.get(id) == Some(&view) {
                ids.push(None);
            }
            let nth = ids.len().to_string();
            let new = derived_id(&[&target.common.id, view, id, &nth], |x| used.contains(x) || view_of.contains_key(x) || made.contains(x));
            made.insert(new.clone());
            ids.push(Some(new));
        });
    }
    if fresh.is_empty() {
        return Cow::Borrowed(imported);
    }
    let mut out = imported.clone();
    each_view(&mut out.folders, &mut |d| {
        let view = d.common.id.clone();
        let mut met: HashMap<String, usize> = HashMap::new();
        let mut own = |id: &mut String| {
            if let Some(ids) = fresh.get(&(view.clone(), id.clone())) {
                let nth = met.entry(id.clone()).or_default();
                if let Some(Some(new)) = ids.get(*nth) {
                    *id = new.clone();
                }
                *nth += 1;
            }
        };
        // What refers to the id means the first object that has it.
        let refer = |id: &mut String| {
            if let Some(Some(new)) = fresh.get(&(view.clone(), id.clone())).and_then(|ids| ids.first()) {
                *id = new.clone();
            }
        };
        each_object(&mut d.children, &mut |o| {
            own(&mut o.common.id);
            o.target_connections.iter_mut().for_each(refer);
            for c in &mut o.source_connections {
                own(&mut c.common.id);
                refer(&mut c.source);
                refer(&mut c.target);
                c.target_connections.iter_mut().for_each(refer);
            }
        });
    });
    Cow::Owned(out)
}

pub(crate) fn each_view(folders: &mut [Folder], f: &mut dyn FnMut(&mut Diagram)) {
    for folder in folders {
        for item in &mut folder.items {
            if let Item::Diagram(d) = item {
                f(d);
            }
        }
        each_view(&mut folder.folders, f);
    }
}

/// Every figure, a figure before those in it.
pub(crate) fn each_object(list: &mut [DiagramObject], f: &mut dyn FnMut(&mut DiagramObject)) {
    for o in list {
        f(o);
        each_object(&mut o.children, f);
    }
}

impl<'a> Importer<'a> {
    fn info(&mut self, text: String) {
        self.status.push(Status { warn: false, text });
    }

    fn warn(&mut self, text: String) {
        self.status.push(Status { warn: true, text });
    }

    /// `true`: the target has an object with this id and class.
    fn check_class(&self, id: &str, kind: &str) -> Result<bool, ImportError> {
        match self.tree.class(id) {
            Some(k) if k != kind => Err(ImportError::ClassMismatch(id.to_string())),
            Some(_) => Ok(true),
            None => Ok(false),
        }
    }

    fn run(&mut self) -> Result<(), ImportError> {
        if self.choices.lenient {
            self.find_missing();
        }
        self.update_model();
        for visit in std::mem::take(&mut self.source.visits) {
            match visit {
                Visit::Folder(f) => self.import_folder(f)?,
                Visit::Item(f, item @ (Item::Element(_) | Item::Relationship(_))) => self.import_concept(f, item)?,
                Visit::Item(f, item @ Item::Diagram(d)) => self.import_view(f, item, d)?,
                Visit::Item(..) => {}
            }
        }
        self.import_profiles();
        self.relink();
        self.reconnect_pass();
        Ok(())
    }

    fn update_model(&mut self) {
        let (imported, choices) = (self.imported, self.choices);
        let target = &mut self.tree.model;
        if !self.opts.update_all || choices.rejects(&target.common.id) {
            return;
        }
        let id = target.common.id.clone();
        let kept = |field, key: Option<&str>| choices.keeps(&id, field, key);
        if !kept(ComparedField::Name, None) {
            target.common.name = imported.common.name.clone();
        }
        if !kept(ComparedField::Documentation, None) {
            target.common.documentation = imported.common.documentation.clone();
        }
        merge_properties(&mut target.common.properties, &imported.common.properties, &kept);
        if !kept(ComparedField::Purpose, None) {
            target.purpose = imported.purpose.clone();
        }
        let name = imported.common.name.clone().unwrap_or_default();
        self.info(format!("Model synchronized: '{name}'"));
    }

    // ── what does not come in (lenient) ──

    /// Find the new concepts and views that cannot or shall not come in, and the new relationships
    /// that need one of them.
    fn find_missing(&mut self) {
        // Ids that will name nothing, and whether they stand for something in the file.
        let mut todo: Vec<(&'a str, bool)> = Vec::new();
        let mut needed_by: HashMap<&'a str, Vec<&'a str>> = HashMap::new();
        let mut ends: Vec<&'a str> = Vec::new();
        let mut place: HashMap<&'a str, usize> = HashMap::new();
        for (at, visit) in self.source.visits.iter().enumerate() {
            let Visit::Item(_, item) = visit else { continue };
            let Some(id) = item.id().filter(|id| !self.tree.known.contains_key(*id)) else { continue };
            place.insert(id, at);
            let impossible = match item {
                Item::Element(e) if catalog::element_type(&e.kind).is_none() => Some(ConflictKind::UnknownType),
                Item::Other(_) => Some(ConflictKind::NotSupported),
                _ => None,
            };
            if let Some(kind) = impossible {
                self.conflicts.push(ImportConflict::of(kind, ConflictOutcome::LeftOut, item));
            }
            if impossible.is_some() || self.choices.rejects(id) {
                todo.push((id, true));
            } else if let Item::Relationship(r) = item {
                for end in [r.source.as_str(), r.target.as_str()] {
                    if self.tree.concept(end).is_none() {
                        needed_by.entry(end).or_default().push(id);
                        ends.push(end);
                    }
                }
            }
        }
        let comes = |end: &str| !self.tree.known.contains_key(end) && self.source.items.get(end).is_some_and(|(_, i)| is_concept(i));
        todo.extend(ends.into_iter().filter(|end| !comes(end)).map(|end| (end, false)));
        let mut met: HashSet<&str> = HashSet::new();
        let mut left_out: Vec<(usize, ImportConflict)> = Vec::new();
        while let Some((id, real)) = todo.pop() {
            if real {
                self.missing.insert(id);
            }
            if !met.insert(id) {
                continue;
            }
            for r in needed_by.get(id).into_iter().flatten() {
                if self.missing.insert(r) {
                    let conflict = ImportConflict::of(ConflictKind::DanglingReference, ConflictOutcome::LeftOut, self.source.items[r].1);
                    left_out.push((place[r], conflict.needing(id, self.source.name(id))));
                    todo.push((r, true));
                }
            }
        }
        left_out.sort_by_key(|(i, _)| *i);
        self.conflicts.extend(left_out.into_iter().map(|(_, c)| c));
    }

    /// Will the target have this object when the import is done, and is it what `sort` asks for?
    fn arrives(&self, id: &str, sort: impl Fn(&Item) -> bool) -> bool {
        match self.tree.known.get(id) {
            Some(Known::Item(i)) => sort(&self.tree.items[*i as usize].item),
            Some(_) => false,
            None => !self.missing.contains(id) && self.source.items.get(id).is_some_and(|(_, item)| sort(item)),
        }
    }

    // ── folders ──

    /// The target's folder that stands for the imported folder at `f` (`addToParentFolder`): a user
    /// folder by id, a top-level folder by type.
    fn target_folder(&self, f: usize) -> Option<u32> {
        let SourceFolder { folder, top, .. } = self.source.folders[f];
        match &folder.kind {
            None => self.tree.folder(&folder.common.id),
            Some(_) => self.tree.top_folder(top.kind.as_deref()),
        }
    }

    /// The folder a new object goes into. A user folder that does not come in gives its contents to
    /// the one around it.
    fn folder_for_new(&self, f: usize) -> Option<u32> {
        let mut f = f;
        loop {
            match (self.target_folder(f), self.source.folders[f].parent) {
                (None, Some(parent)) if self.passed_over.contains(&f) => f = parent,
                (found, _) => return found,
            }
        }
    }

    fn folder_for_item(&self, f: usize, item: &Item) -> Result<u32, ImportError> {
        let own = || self.tree.top_folder(Some(own_folder(item)));
        let found = match item.id() {
            Some(id) if self.choices.keeps(id, ComparedField::Folder, None) => None,
            _ => self.folder_for_new(f),
        };
        let found = if self.choices.lenient {
            // Never into a folder of another sort, whatever the file says.
            found.filter(|f| self.tree.takes(*f, item)).or_else(own)
        } else if matches!(item, Item::Relationship(_)) {
            found.or_else(own)
        } else {
            found
        };
        found.ok_or(ImportError::MissingParentFolder)
    }

    /// The data of a new object, without what the review rejected.
    fn chosen(&self, common: &Common) -> Common {
        let id = common.id.as_str();
        if !self.choices.fields.contains_key(id) {
            return common.clone();
        }
        let rest = common.extra_children.iter().filter(|n| n.name != "feature").cloned().collect();
        let mut out = Common { id: common.id.clone(), name: common.name.clone(), extra_children: rest, ..Default::default() };
        update_common(&mut out, common, |field, key| self.choices.keeps(id, field, key));
        out
    }

    fn import_folder(&mut self, at: usize) -> Result<(), ImportError> {
        let SourceFolder { folder: f, parent, .. } = self.source.folders[at];
        let (id, user, lenient) = (f.common.id.as_str(), f.kind.is_none(), self.choices.lenient);
        let name = f.common.name.clone().unwrap_or_default();
        // A top-level folder without a type has no place in a model.
        if self.choices.rejects(id) || (lenient && user && parent.is_none()) {
            self.passed_over.insert(at);
            return Ok(());
        }
        let known = if self.check_class(id, "Folder")? { self.tree.folder(id) } else { None };
        // A user folder here and a top-level folder there are not the same.
        let known = known.filter(|k| !lenient || self.tree.folders[*k as usize].folder.kind.is_none() == user);
        let existing = known.or_else(|| if user { None } else { self.tree.top_folder(f.kind.as_deref()) });
        let Some(folder) = existing else {
            let clone = Folder { common: self.chosen(&f.common), kind: f.kind.clone(), folders: vec![], items: vec![] };
            // Without a parent: a new top-level folder (the target had none of this type).
            let parent = match parent.map(|p| self.folder_for_new(p)) {
                Some(None) if lenient => {
                    self.passed_over.insert(at);
                    return Ok(());
                }
                Some(into) => Some(into.ok_or(ImportError::MissingParentFolder)?),
                None => None,
            };
            self.info(format!("Folder added: '{name}'"));
            self.tree.add_folder(id, clone, parent);
            return Ok(());
        };
        let choices = self.choices;
        let target = &mut self.tree.folders[folder as usize].folder;
        let own = target.common.id.clone();
        if choices.rejects(&own) {
            return Ok(());
        }
        if (user && self.opts.update) || (!user && self.opts.update_all) {
            update_common(&mut target.common, &f.common, |field, key| choices.keeps(&own, field, key));
            target.kind = f.kind.clone();
            self.info(format!("Folder synchronized: '{name}'"));
        } else if user {
            self.info(format!("Folder not updated: '{name}'"));
        }
        // Existing user folders are re-parented on update (`AddFolderCommand`).
        if let Some(p) = parent.filter(|_| user && self.opts.update && !choices.keeps(id, ComparedField::Folder, None)) {
            match self.target_folder(p) {
                Some(parent) => self.tree.move_folder(folder, parent),
                None if lenient => {}
                None => return Err(ImportError::MissingParentFolder),
            }
        }
        Ok(())
    }

    /// `addToParentFolder` for an existing concept or view: append to the target folder (no-op if it
    /// is there).
    fn place(&mut self, item: u32, f: usize) -> Result<(), ImportError> {
        let slot = &self.tree.items[item as usize];
        if self.choices.keeps(slot.id(), ComparedField::Folder, None) {
            return Ok(());
        }
        match self.target_folder(f) {
            Some(folder) if !self.choices.lenient || self.tree.takes(folder, &slot.item) => self.tree.move_item(item, folder),
            None if !self.choices.lenient && !matches!(slot.item, Item::Relationship(_)) => return Err(ImportError::MissingParentFolder),
            _ => {}
        }
        Ok(())
    }

    // ── concepts ──

    /// Add a copy without profile links (they are set after the profiles are imported) and without
    /// figures.
    fn add(&mut self, folder: usize, item: &'a Item) -> Result<u32, ImportError> {
        let into = self.folder_for_item(folder, item)?;
        let mut common = self.chosen(item_common(item).expect("a concept or view"));
        common.extra_attrs.retain(|(k, _)| k != "profiles");
        let new = match item {
            Item::Element(e) => Item::Element(Box::new(Element { common, kind: e.kind.clone() })),
            Item::Relationship(r) => Item::Relationship(Box::new(Relationship { common, ..(**r).clone() })),
            Item::Diagram(d) => {
                let viewpoint = d.viewpoint.clone().filter(|_| !self.choices.keeps(&common.id, ComparedField::Viewpoint, None));
                Item::Diagram(Box::new(Diagram { common, viewpoint, children: Vec::new() }))
            }
            Item::Other(_) => unreachable!("not imported"),
        };
        Ok(self.tree.add_item(item.id(), new, into))
    }

    /// Import a concept, and right after a relationship the ends that are not there yet (out of
    /// traversal order, as Archi does).
    fn import_concept(&mut self, folder: usize, item: &'a Item) -> Result<(), ImportError> {
        let mut todo = vec![(folder, item)];
        let mut first = true;
        while let Some((folder, item)) = todo.pop() {
            let id = item.id().unwrap_or_default();
            if !std::mem::take(&mut first) && self.tree.known.contains_key(id) {
                continue;
            }
            if !self.import_one(folder, item)? {
                continue;
            }
            if let Item::Relationship(r) = item {
                // The source, and all it needs, comes before the target.
                let ends = [r.target.as_str(), r.source.as_str()].into_iter().filter(|end| !self.tree.known.contains_key(*end));
                todo.extend(ends.filter_map(|end| self.source.items.get(end)).filter(|(_, i)| is_concept(i)));
            }
        }
        Ok(())
    }

    /// `false`: nothing done.
    fn import_one(&mut self, folder: usize, item: &'a Item) -> Result<bool, ImportError> {
        let kind = item_kind(item);
        let common = item_common(item).expect("a concept");
        let (id, choices) = (common.id.as_str(), self.choices);
        let what = if matches!(item, Item::Relationship(_)) { "Relationship" } else { "Element" };
        let name = label(&common.name, kind);
        if self.missing.contains(id) || choices.rejects(id) {
            return Ok(false);
        }
        if !self.check_class(id, kind)? {
            self.add(folder, item)?;
            self.info(format!("{what} added: '{name}'"));
        } else if self.opts.update {
            let at = self.tree.item(id).expect("a known concept");
            let target = item_common_mut(&mut self.tree.items[at as usize].item).expect("a concept");
            update_common(target, common, |field, key| choices.keeps(id, field, key));
            self.info(format!("{what} synchronized: '{name}'"));
            if let Item::Relationship(r) = item {
                self.set_ends(at, item, r);
            }
            self.place(at, folder)?;
        } else {
            if self.done.insert(id) {
                self.info(format!("{what} not updated: '{name}'"));
            }
            return Ok(false);
        }
        self.done.insert(id);
        self.relink_profiles.push(id);
        Ok(true)
    }

    /// `SetRelationshipEndsCommand` for an existing relationship.
    fn set_ends(&mut self, at: u32, item: &Item, r: &Relationship) {
        let Some(now) = self.tree.relationship(at) else { return };
        let keep = |field| self.choices.keeps(&r.common.id, field, None);
        let source = if keep(ComparedField::Source) { &now.source } else { &r.source };
        let target = if keep(ComparedField::Target) { &now.target } else { &r.target };
        if *source == now.source && *target == now.target {
            return;
        }
        if self.choices.lenient {
            if let Some(end) = [source, target].into_iter().find(|end| !self.arrives(end, is_concept)) {
                let conflict = ImportConflict::of(ConflictKind::DanglingReference, ConflictOutcome::EndsKept, item);
                self.conflicts.push(conflict.needing(end, self.source.name(end)));
                return;
            }
        }
        let (source, target) = (source.clone(), target.clone());
        self.give_ends(at, source, target);
    }

    fn give_ends(&mut self, at: u32, source: String, target: String) {
        let Item::Relationship(r) = &mut self.tree.items[at as usize].item else { return };
        let old = (std::mem::replace(&mut r.source, source), std::mem::replace(&mut r.target, target));
        if (at as usize) < self.old_items {
            self.ends_before.entry(at).or_insert(old);
        }
    }

    /// The relationships that are new (`true`) or have other ends now.
    fn related(&self) -> Vec<(u32, bool)> {
        let changed = |(at, (source, target)): (&u32, &(String, String))| {
            let r = self.tree.relationship(*at)?;
            (r.source != *source || r.target != *target).then_some((*at, false))
        };
        let mut out: Vec<(u32, bool)> = self.ends_before.iter().filter_map(changed).collect();
        out.sort_unstable();
        let new = self.old_items as u32..self.tree.items.len() as u32;
        out.extend(new.filter(|at| self.tree.relationship(*at).is_some()).map(|at| (at, true)));
        out
    }

    // ── specializations and images ──

    /// `importImageBytes`: bring the bytes of an imported image into the target. Returns its path
    /// there: that of the same bytes, else its own, else (another image has it) a new one.
    fn copy_image(&mut self, path: &'a str) -> String {
        if let Some(known) = self.copied_images.get(path) {
            return known.clone();
        }
        let imported = self.imported;
        let copied = match imported.images.get(path) {
            None => path.to_string(),
            Some(bytes) => match self.image_paths.get(bytes.as_slice()) {
                Some(same) => same.clone(),
                None => {
                    let Model { images, common, .. } = &mut self.tree.model;
                    let new = if crate::edit::is_image_path(path) && !images.contains_key(path) {
                        path.to_string()
                    } else {
                        let extension = path.rsplit_once('.').map(|(_, e)| e).filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()));
                        let name = |id: &str| format!("images/{id}.{}", extension.unwrap_or("png").to_lowercase());
                        name(&derived_id(&[&common.id, path], |id| images.contains_key(&name(id))))
                    };
                    images.insert(new.clone(), bytes.clone());
                    self.image_paths.insert(bytes, new.clone());
                    new
                }
            },
        };
        self.copied_images.insert(path, copied.clone());
        copied
    }

    fn import_profiles(&mut self) {
        let (imported, choices) = (self.imported, self.choices);
        let model_id = self.tree.model.common.id.clone();
        if choices.rejects(&model_id) {
            return;
        }
        let mut places: HashMap<(String, String), usize> = HashMap::new();
        let mut ids: HashSet<String> = HashSet::new();
        // New ones go behind the last profile (profiles are the model's last children).
        let mut end = self.tree.model.common.extra_children.iter().rposition(|n| n.name == "profile").map(|i| i + 1);
        for (i, n) in self.tree.model.common.extra_children.iter().enumerate().filter(|(_, n)| n.name == "profile") {
            places.entry(profile_key(n)).or_insert(i);
            ids.insert(profile_id(n).to_string());
        }
        for p in profiles(imported) {
            let (key, name) = (profile_key(p), p.attr("name").unwrap_or("").to_string());
            if choices.keeps(&model_id, ComparedField::Specialization, Some(&name)) {
                continue;
            }
            let place = places.get(&key).copied();
            if place.is_some() && !self.opts.update {
                self.info(format!("Specialization not updated: '{name}'"));
                continue;
            }
            let mut new = p.clone();
            let image = p.attr("imagePath").map(|path| self.copy_image(path));
            if let Some(i) = place {
                let target = &mut self.tree.model.common.extra_children[i];
                new.set_attr("id", profile_id(target).to_string());
                // Without an image in the file the target keeps its own.
                if let Some(image) = image.or_else(|| target.attr("imagePath").map(str::to_string)) {
                    new.set_attr("imagePath", image);
                }
                let same_attrs = target.attrs.len() == new.attrs.len() && new.attrs.iter().all(|a| target.attrs.contains(a));
                if !same_attrs || target.children != new.children || target.text != new.text {
                    *target = new;
                }
                self.info(format!("Specialization synchronized: '{name}'"));
                continue;
            }
            if let Some(image) = image {
                new.set_attr("imagePath", image);
            }
            let id = profile_id(p);
            if choices.lenient && (id.is_empty() || ids.contains(id) || self.tree.known.contains_key(id)) {
                let taken = |x: &str| ids.contains(x) || self.tree.known.contains_key(x);
                new.set_attr("id", derived_id(&[&model_id, "profile", id, &key.0, &key.1], taken));
                let conflict = ImportConflict::new(ConflictKind::IdTaken, ConflictOutcome::NewId, ComparedKind::Model, &model_id);
                let (field, key) = (Some(ComparedField::Specialization), Some(name.clone()));
                self.conflicts.push(ImportConflict { name: Some(name.clone()), imported: Some(id.to_string()), field, key, ..conflict });
            }
            ids.insert(profile_id(&new).to_string());
            let children = &mut self.tree.model.common.extra_children;
            let at = end.unwrap_or(children.len());
            children.insert(at, new);
            places.insert(key, at);
            end = Some(at + 1);
            self.info(format!("Specialization added: '{name}'"));
        }
    }

    /// `UpdateProfilesCommand`: added/updated concepts get the target profiles matching the
    /// imported ones (type + lower-case name).
    fn relink(&mut self) {
        let imported_profiles: HashMap<&str, (String, String)> = profiles(self.imported).map(|n| (profile_id(n), profile_key(n))).collect();
        let mut target_profiles: HashMap<(String, String), String> = HashMap::new();
        for n in profiles(&self.tree.model) {
            target_profiles.entry(profile_key(n)).or_insert_with(|| profile_id(n).to_string());
        }
        for id in std::mem::take(&mut self.relink_profiles) {
            let Some(at) = self.tree.item(id).filter(|_| !self.choices.keeps(id, ComparedField::Specialization, None)) else { continue };
            let links = |c: &'a Common| c.extra_attrs.iter().find(|(k, _)| k == "profiles").map(|(_, v)| v.as_str());
            let links = self.source.items.get(id).and_then(|(_, item)| links(item_common(item)?)).unwrap_or_default();
            let wanted: Vec<_> = links.split_whitespace().filter_map(|p| imported_profiles.get(p)).collect();
            let found: Vec<&str> = wanted.iter().filter_map(|key| target_profiles.get(*key)).map(String::as_str).collect();
            // Of a rejected specialization: the concept keeps what it has.
            if self.choices.lenient && found.len() < wanted.len() && (at as usize) < self.old_items {
                continue;
            }
            set_profiles(item_common_mut(&mut self.tree.items[at as usize].item).expect("a concept"), found.join(" "));
        }
    }
}
