//! Model diff (backlog 49): the ops that turn one model into another.
//!
//! Objects are matched by id. An object whose identity changed (another type, another concept
//! shown, another kind of folder) counts as removed and inserted. Applied to `a`, the ops give a
//! model equal to `b`: the same tree, order, attributes, kept XML and images.
//!
//! The diff works on a copy of `a` and applies each op it produces at once, so positions always
//! refer to the current state. In order:
//! 1. remove what `b` does not have: connections, figures, concepts and views, folders (only the
//!    top-most; what `b` keeps from inside a removed container comes back in the next steps);
//! 2. place folders and folder items as in `b`, top-down: move what exists, insert what is new
//!    (views first without their figures);
//! 3. place every view's figures as in `b`, top-down;
//! 4. place connections per owning figure; one in the wrong place or with other ends is removed
//!    and inserted again;
//! 5. fields, walking both trees side by side (their structure is equal now): names,
//!    documentation, properties, kept attributes and children (fine ops where they reproduce `b`
//!    exactly, else the whole list), bounds, viewpoints, bendpoints, relationship ends,
//!    `targetConnections` lists, the model's purpose, version and images.
//!
//! Lists that already match are skipped, so a small change to a big model costs little more than
//! a walk over it.
//!
//! The diff for a [`Patch`] ([`gentle_diff`]) makes the same model with ops that say more about what
//! happened, so that they can be merged with what others changed: what `b` keeps from inside a
//! removed folder, view or figure is moved out before the container goes.
//!
//! Imports, model merges and script runs commit these ops instead of replacing
//! the whole model, so history, sync and undo see what really changed. Compare (59), three-way
//! merge (60) and import with review (61) build on it.

use std::collections::{HashMap, HashSet};

use super::*;

/// The ops that turn `a` into `b` (see the module documentation). Both must be the same model (the
/// same model id).
pub fn diff(a: &Model, b: &Model) -> Vec<Op> {
    diff_indexed(a, ModelIndex::build(a), b)
}

/// As [`diff`], with an index of `a` to start from (the editor's).
pub(crate) fn diff_indexed(a: &Model, ax: ModelIndex, b: &Model) -> Vec<Op> {
    run_diff(a, ax, b, false)
}

/// As [`diff_indexed`], with the ops of a patch (see the module documentation).
pub(super) fn gentle_diff(a: &Model, ax: ModelIndex, b: &Model) -> Vec<Op> {
    run_diff(a, ax, b, true)
}

fn run_diff(a: &Model, ax: ModelIndex, b: &Model, gentle: bool) -> Vec<Op> {
    let mut d = Differ { w: a.clone(), ix: ax, b, bmap: b_map(b), ops: Vec::new(), gentle, emptied: Vec::new() };
    d.remove_missing();
    d.place_folders();
    d.place_objects();
    d.place_connections();
    let emptied = std::mem::take(&mut d.emptied);
    d.remove(emptied);
    d.update_fields();
    d.ops
}

/// Apply ops (a diff, or a transaction's ops) to a model.
pub fn patch(model: Model, ops: Vec<Op>) -> Result<Model, EditError> {
    let mut model = model;
    let mut index = ModelIndex::build(&model);
    run(&mut model, &mut index, ops)?;
    Ok(model)
}

/// What an id names in `b`.
enum BRef<'b> {
    Folder(&'b Folder),
    Item(&'b Item),
    Object(&'b DiagramObject),
    Connection(&'b Connection),
}

/// Every id of `b`, without copying a string (lighter than a full index).
fn b_map(b: &Model) -> HashMap<&str, BRef<'_>> {
    let mut map = HashMap::new();
    walk_folders(&b.folders, &mut |f| {
        map.insert(f.common.id.as_str(), BRef::Folder(f));
        for item in &f.items {
            if let Some(id) = item.id() {
                map.insert(id, BRef::Item(item));
            }
        }
    });
    for d in b.diagrams() {
        walk_objects(&d.children, &mut |o| {
            map.insert(o.common.id.as_str(), BRef::Object(o));
            for c in &o.source_connections {
                map.insert(c.common.id.as_str(), BRef::Connection(c));
            }
        });
    }
    map
}

/// The first id that is there twice in a damaged file, or empty: the diff cannot tell such objects apart.
pub(super) fn ambiguous_id(m: &Model) -> Option<String> {
    fn note<'m>(id: &'m str, seen: &mut HashSet<&'m str>, found: &mut Option<String>) {
        if (id.is_empty() || !seen.insert(id)) && found.is_none() {
            *found = Some(id.to_string());
        }
    }
    let (mut seen, mut found) = (HashSet::new(), None);
    note(&m.common.id, &mut seen, &mut found);
    walk_folders(&m.folders, &mut |f| {
        note(&f.common.id, &mut seen, &mut found);
        f.items.iter().filter_map(Item::id).for_each(|id| note(id, &mut seen, &mut found));
    });
    for d in m.diagrams() {
        walk_objects(&d.children, &mut |o| {
            note(&o.common.id, &mut seen, &mut found);
            o.source_connections.iter().for_each(|c| note(&c.common.id, &mut seen, &mut found));
        });
    }
    found
}

struct Differ<'b> {
    /// Working copy of `a`, kept in step with the ops.
    w: Model,
    ix: ModelIndex,
    b: &'b Model,
    bmap: HashMap<&'b str, BRef<'b>>,
    ops: Vec<Op>,
    /// Make the ops of a patch.
    gentle: bool,
    /// Removals of containers `b` keeps something from: they run once that is moved out.
    emptied: Vec<Op>,
}

fn same_item(a: &Item, b: &Item) -> bool {
    match (a, b) {
        (Item::Element(x), Item::Element(y)) => x.kind == y.kind,
        (Item::Relationship(x), Item::Relationship(y)) => x.kind == y.kind,
        (Item::Diagram(_), Item::Diagram(_)) => true,
        (Item::Other(x), Item::Other(y)) => x == y,
        _ => false,
    }
}

fn same_object(a: &DiagramObject, b: &DiagramObject) -> bool {
    a.kind == b.kind && a.archimate_element == b.archimate_element
}

/// A connection stays in place only with the same identity and the same ends.
fn same_connection(a: &Connection, b: &Connection) -> bool {
    a.kind == b.kind && a.archimate_relationship == b.archimate_relationship && a.source == b.source && a.target == b.target
}

/// A folder without its contents (they are placed one by one).
pub(super) fn folder_shell(f: &Folder) -> Folder {
    Folder { common: f.common.clone(), kind: f.kind.clone(), folders: Vec::new(), items: Vec::new() }
}

/// An item as inserted: a view without its figures (placed in step 3).
pub(super) fn item_shell(item: &Item) -> Item {
    match item {
        Item::Diagram(d) => Item::Diagram(Box::new(Diagram { common: d.common.clone(), viewpoint: d.viewpoint.clone(), children: Vec::new() })),
        other => other.clone(),
    }
}

/// A figure as inserted: without children and connections (placed in steps 3 and 4).
pub(super) fn object_shell(o: &DiagramObject) -> DiagramObject {
    DiagramObject { children: Vec::new(), source_connections: Vec::new(), target_connections: Vec::new(), ..o.clone() }
}

pub(super) fn connection_shell(c: &Connection) -> Connection {
    Connection { target_connections: Vec::new(), ..c.clone() }
}

fn walk_folders<'m>(folders: &'m [Folder], f: &mut dyn FnMut(&'m Folder)) {
    for folder in folders {
        f(folder);
        walk_folders(&folder.folders, f);
    }
}

fn folder_ids(list: &[Folder]) -> impl Iterator<Item = &str> {
    list.iter().map(|f| f.common.id.as_str())
}

fn object_ids(list: &[DiagramObject]) -> impl Iterator<Item = &str> {
    list.iter().map(|o| o.common.id.as_str())
}

/// Same figures in the same places, with the same connections in the same places (fields aside).
fn same_tree(wl: &[DiagramObject], bl: &[DiagramObject]) -> bool {
    wl.len() == bl.len()
        && wl.iter().zip(bl).all(|(w, b)| {
            w.common.id == b.common.id
                && w.source_connections.len() == b.source_connections.len()
                && w.source_connections.iter().zip(&b.source_connections).all(|(x, y)| x.common.id == y.common.id && same_connection(x, y))
                && same_tree(&w.children, &b.children)
        })
}

/// Top-most folders `b` does not have (a folder inside one goes with it), and the missing items
/// of the folders that stay.
fn missing_folders(list: &[Folder], inside: bool, bmap: &HashMap<&str, BRef>, items: &mut Vec<Op>, folders: &mut Vec<Op>) {
    for f in list {
        let kept = matches!(bmap.get(f.common.id.as_str()), Some(BRef::Folder(bf)) if bf.kind == f.kind);
        if !kept && !inside {
            folders.push(Op::RemoveFolder { id: f.common.id.clone() });
        }
        let gone = inside || !kept;
        if !gone {
            for item in &f.items {
                let Some(id) = item.id() else { continue };
                if !matches!(bmap.get(id), Some(BRef::Item(bi)) if same_item(item, bi)) {
                    items.push(Op::RemoveItem { id: id.to_string() });
                }
            }
        }
        missing_folders(&f.folders, gone, bmap, items, folders);
    }
}

/// What `b` has of a container and its contents: under the same identity, or as something else.
#[derive(Default)]
struct Kept {
    same: bool,
    other: bool,
}

impl Kept {
    /// Can the container's contents be moved out before it goes?
    fn movable(&self) -> bool {
        self.same && !self.other
    }
}

/// Is figure `o` one `b` has too?
fn keeps_object(o: &DiagramObject, bmap: &HashMap<&str, BRef>) -> bool {
    matches!(bmap.get(o.common.id.as_str()), Some(BRef::Object(bo)) if same_object(o, bo))
}

fn kept_in_objects(list: &[DiagramObject], bmap: &HashMap<&str, BRef>, kept: &mut Kept) {
    walk_objects(list, &mut |o| {
        let same = keeps_object(o, bmap);
        kept.same |= same;
        kept.other |= !same && bmap.contains_key(o.common.id.as_str());
    });
}

fn kept_in_item(item: &Item, bmap: &HashMap<&str, BRef>, kept: &mut Kept) {
    if let Some(b) = item.id().and_then(|id| bmap.get(id)) {
        let same = matches!(b, BRef::Item(bi) if same_item(item, bi));
        kept.same |= same;
        kept.other |= !same;
    }
    if let Item::Diagram(d) = item {
        kept_in_objects(&d.children, bmap, kept);
    }
}

fn kept_in_folder(f: &Folder, bmap: &HashMap<&str, BRef>, kept: &mut Kept) {
    for s in &f.folders {
        if let Some(b) = bmap.get(s.common.id.as_str()) {
            let same = matches!(b, BRef::Folder(bf) if bf.kind == s.kind);
            kept.same |= same;
            kept.other |= !same;
        }
        kept_in_folder(s, bmap, kept);
    }
    f.items.iter().for_each(|i| kept_in_item(i, bmap, kept));
}

impl Differ<'_> {
    /// Does the container that `op` removes hold something `b` keeps, which can be moved out first?
    fn empties(&self, op: &Op) -> bool {
        let (at, mut kept) = (self.at(), Kept::default());
        let id = match op {
            Op::RemoveObject { id } => {
                at.object(id).into_iter().for_each(|(_, o)| kept_in_objects(&o.children, &self.bmap, &mut kept));
                id
            }
            Op::RemoveItem { id } => {
                if let Some(Item::Diagram(d)) = at.item(id) {
                    kept_in_objects(&d.children, &self.bmap, &mut kept);
                }
                id
            }
            Op::RemoveFolder { id } => {
                at.folder(id).into_iter().for_each(|f| kept_in_folder(f, &self.bmap, &mut kept));
                id
            }
            _ => return false,
        };
        self.gentle && kept.movable() && !self.bmap.contains_key(id.as_str())
    }

    fn emit(&mut self, op: Op) {
        apply(&mut self.w, &mut self.ix, op.clone()).unwrap_or_else(|e| panic!("diff produced an op that does not apply ({e}): {op:?}"));
        self.ops.push(op);
    }

    fn at(&self) -> Indexed<'_> {
        Indexed { model: &self.w, index: &self.ix }
    }

    /// Is `id` at position `at` of `parent`'s list in the working copy?
    fn is_at(&self, id: &str, parent: &str, at: usize) -> bool {
        self.at().parent(id) == Some(parent) && self.at().position(id) == Some(at)
    }

    // ── 1. removals ──

    fn remove_missing(&mut self) {
        let mut ops = Vec::new();
        {
            let (w, bmap) = (self.at(), &self.bmap);
            let mut connections = Vec::new();
            let mut removed = HashSet::new();
            let mut top_objects = Vec::new();
            for d in w.model.diagrams() {
                // Parents come before their children, so a figure inside a removed one is skipped.
                walk_objects(&d.children, &mut |o| {
                    let kept = keeps_object(o, bmap);
                    if !kept {
                        let inside = w.parent(&o.common.id).is_some_and(|p| removed.contains(p));
                        removed.insert(o.common.id.clone());
                        if !inside {
                            top_objects.push(o.common.id.clone());
                        }
                    }
                    for c in &o.source_connections {
                        if !matches!(bmap.get(c.common.id.as_str()), Some(BRef::Connection(bc)) if same_connection(c, bc)) {
                            connections.push(c.common.id.clone());
                        }
                    }
                });
            }
            ops.extend(connections.into_iter().map(|id| Op::RemoveConnection { id }));
            ops.extend(top_objects.into_iter().map(|id| Op::RemoveObject { id }));
            let (mut items, mut folders) = (Vec::new(), Vec::new());
            missing_folders(&w.model.folders, false, bmap, &mut items, &mut folders);
            ops.extend(items);
            ops.extend(folders);
        }
        let (later, ops) = ops.into_iter().partition(|op| self.empties(op));
        self.emptied = later;
        self.remove(ops);
    }

    fn remove(&mut self, ops: Vec<Op>) {
        for op in ops {
            // A connection may already be gone with a figure removed before it.
            let gone = match &op {
                Op::RemoveConnection { id } | Op::RemoveObject { id } | Op::RemoveItem { id } | Op::RemoveFolder { id } => self.ix.kind(id).is_none(),
                _ => false,
            };
            if !gone {
                self.emit(op);
            }
        }
    }

    // ── 2. folders and items ──

    fn place_folders(&mut self) {
        let b = self.b;
        let model_id = b.common.id.as_str();
        if !folder_ids(&self.w.folders).eq(folder_ids(&b.folders)) {
            for (i, top) in b.folders.iter().enumerate() {
                self.place_folder(model_id, i, top);
            }
        }
        for top in &b.folders {
            self.place_folder_contents(top);
        }
    }

    fn place_folder(&mut self, parent: &str, at: usize, f: &Folder) {
        let id = f.common.id.as_str();
        if self.ix.kind(id) == Some(Kind::Folder) {
            if !self.is_at(id, parent, at) {
                self.emit(Op::MoveFolder { id: id.to_string(), parent: parent.to_string(), index: Some(at) });
            }
        } else {
            self.emit(Op::InsertFolder { parent: parent.to_string(), index: Some(at), folder: Box::new(folder_shell(f)) });
        }
    }

    fn place_folder_contents(&mut self, f: &Folder) {
        let id = f.common.id.as_str();
        let (folders_match, items_match) = {
            let wf = self.at().folder(id).expect("folder placed");
            (folder_ids(&wf.folders).eq(folder_ids(&f.folders)), wf.items.iter().map(Item::id).eq(f.items.iter().map(Item::id)))
        };
        if !folders_match {
            for (i, sub) in f.folders.iter().enumerate() {
                self.place_folder(id, i, sub);
            }
        }
        for sub in &f.folders {
            self.place_folder_contents(sub);
        }
        if items_match {
            return;
        }
        for (i, item) in f.items.iter().enumerate() {
            let Some(item_id) = item.id() else { continue };
            if matches!(self.ix.kind(item_id), Some(Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other)) {
                if !self.is_at(item_id, id, i) {
                    self.emit(Op::MoveItem { id: item_id.to_string(), folder: id.to_string(), index: Some(i) });
                }
            } else {
                self.emit(Op::InsertItem { folder: id.to_string(), index: Some(i), item: item_shell(item) });
            }
        }
    }

    // ── 3. figures ──

    /// Views whose figures and connections are already in place (most of them, for a small change).
    fn settled(&self, d: &Diagram) -> bool {
        self.at().diagram(&d.common.id).is_some_and(|wd| same_tree(&wd.children, &d.children))
    }

    fn place_objects(&mut self) {
        let b = self.b;
        for d in b.diagrams() {
            if !self.settled(d) {
                self.place_children(&d.common.id, &d.children);
            }
        }
    }

    /// Children of a view or figure.
    fn children_of(&self, id: &str) -> Option<&Vec<DiagramObject>> {
        match self.at().diagram(id) {
            Some(d) => Some(&d.children),
            None => self.at().object(id).map(|(_, o)| &o.children),
        }
    }

    fn place_children(&mut self, parent: &str, children: &[DiagramObject]) {
        let matches = self.children_of(parent).is_some_and(|wl| object_ids(wl).eq(object_ids(children)));
        if !matches {
            for (i, o) in children.iter().enumerate() {
                let id = o.common.id.as_str();
                if self.ix.kind(id) == Some(Kind::Object) {
                    if !self.is_at(id, parent, i) {
                        self.emit(Op::MoveObject { id: id.to_string(), parent: parent.to_string(), index: Some(i) });
                    }
                } else {
                    self.emit(Op::InsertObject { parent: parent.to_string(), index: Some(i), object: Box::new(object_shell(o)) });
                }
            }
        }
        for o in children {
            self.place_children(&o.common.id, &o.children);
        }
    }

    // ── 4. connections ──

    fn place_connections(&mut self) {
        let b = self.b;
        for d in b.diagrams() {
            if self.settled(d) {
                continue;
            }
            let mut owners = Vec::new();
            walk_objects(&d.children, &mut |o| owners.push(o));
            for o in owners {
                let matches = self.at().object(&o.common.id).is_some_and(|(_, wo)| {
                    wo.source_connections.len() == o.source_connections.len()
                        && wo.source_connections.iter().zip(&o.source_connections).all(|(x, y)| x.common.id == y.common.id && same_connection(x, y))
                });
                if matches {
                    continue;
                }
                for (i, c) in o.source_connections.iter().enumerate() {
                    let id = c.common.id.as_str();
                    let in_place = self.is_at(id, &o.common.id, i) && self.at().connection(id).is_some_and(|(_, _, wc)| same_connection(wc, c));
                    if in_place {
                        continue;
                    }
                    if self.ix.kind(id) == Some(Kind::Connection) {
                        self.emit(Op::RemoveConnection { id: id.to_string() });
                    }
                    let connection = Box::new(connection_shell(c));
                    self.emit(Op::InsertConnection { owner: o.common.id.clone(), index: Some(i), target_index: None, connection });
                }
            }
        }
    }

    // ── 5. fields ──

    fn update_fields(&mut self) {
        let (w, b) = (&self.w, self.b);
        let mut ops = Vec::new();
        common_ops(&b.common.id, &w.common, &b.common, &mut ops);
        if w.purpose != b.purpose {
            ops.push(Op::SetPurpose { purpose: b.purpose.clone() });
        }
        if w.version != b.version {
            ops.push(Op::SetModelVersion { version: b.version.clone() });
        }
        folder_fields(&w.folders, &b.folders, &mut ops);
        let paths: std::collections::BTreeSet<&String> = w.images.keys().chain(b.images.keys()).collect();
        for path in paths {
            if w.images.get(path) != b.images.get(path) {
                ops.push(Op::SetImage { path: path.clone(), bytes: b.images.get(path).cloned() });
            }
        }
        for op in ops {
            self.emit(op);
        }
    }
}

/// Field ops for two folder lists of equal structure (after placement).
fn folder_fields(wl: &[Folder], bl: &[Folder], ops: &mut Vec<Op>) {
    for (wf, bf) in wl.iter().zip(bl) {
        debug_assert_eq!(wf.common.id, bf.common.id);
        common_ops(&bf.common.id, &wf.common, &bf.common, ops);
        folder_fields(&wf.folders, &bf.folders, ops);
        for (wi, bi) in wf.items.iter().zip(&bf.items) {
            match (wi, bi) {
                (Item::Element(we), Item::Element(be)) => common_ops(&be.common.id, &we.common, &be.common, ops),
                (Item::Relationship(wr), Item::Relationship(br)) => {
                    common_ops(&br.common.id, &wr.common, &br.common, ops);
                    if (&wr.source, &wr.target) != (&br.source, &br.target) {
                        ops.push(Op::SetEnds { id: br.common.id.clone(), source: br.source.clone(), target: br.target.clone() });
                    }
                }
                (Item::Diagram(wd), Item::Diagram(bd)) => {
                    common_ops(&bd.common.id, &wd.common, &bd.common, ops);
                    if wd.viewpoint != bd.viewpoint {
                        ops.push(Op::SetViewpoint { id: bd.common.id.clone(), viewpoint: bd.viewpoint.clone() });
                    }
                    object_fields(&wd.children, &bd.children, ops);
                }
                _ => {}
            }
        }
    }
}

/// Field ops for two figure lists of equal structure (after placement).
fn object_fields(wl: &[DiagramObject], bl: &[DiagramObject], ops: &mut Vec<Op>) {
    for (wo, bo) in wl.iter().zip(bl) {
        debug_assert_eq!(wo.common.id, bo.common.id);
        common_ops(&bo.common.id, &wo.common, &bo.common, ops);
        if wo.bounds != bo.bounds {
            ops.push(Op::SetBounds { id: bo.common.id.clone(), bounds: bo.bounds });
        }
        if wo.target_connections != bo.target_connections {
            ops.push(Op::SetTargetConnections { id: bo.common.id.clone(), ids: bo.target_connections.clone() });
        }
        for (wc, bc) in wo.source_connections.iter().zip(&bo.source_connections) {
            debug_assert_eq!(wc.common.id, bc.common.id);
            common_ops(&bc.common.id, &wc.common, &bc.common, ops);
            if wc.bendpoints != bc.bendpoints {
                ops.push(Op::SetBendpoints { id: bc.common.id.clone(), bendpoints: bc.bendpoints.clone() });
            }
            if wc.target_connections != bc.target_connections {
                ops.push(Op::SetTargetConnections { id: bc.common.id.clone(), ids: bc.target_connections.clone() });
            }
        }
        object_fields(&wo.children, &bo.children, ops);
    }
}

/// Ops for the shared fields of one object. Kept attributes and children get fine ops
/// (`SetAttr`, `SetFeature`, `SetContent`) when those reproduce `b` exactly, order included; else
/// the whole list is set.
fn common_ops(id: &str, a: &Common, b: &Common, ops: &mut Vec<Op>) {
    if a.name != b.name {
        ops.push(Op::SetName { id: id.to_string(), name: b.name.clone() });
    }
    if a.documentation != b.documentation {
        ops.push(Op::SetDocumentation { id: id.to_string(), documentation: b.documentation.clone() });
    }
    if a.properties != b.properties {
        ops.push(Op::SetProperties { id: id.to_string(), properties: b.properties.clone() });
    }
    if a.extra_attrs != b.extra_attrs {
        let mut sim = a.clone();
        let mut fine = Vec::new();
        for (key, value) in &b.extra_attrs {
            if !a.extra_attrs.iter().any(|(k, v)| k == key && v == value) {
                put_attr(&mut sim, key, Some(value.clone()));
                fine.push(Op::SetAttr { id: id.to_string(), key: key.clone(), value: Some(value.clone()) });
            }
        }
        for (key, _) in &a.extra_attrs {
            if !b.extra_attrs.iter().any(|(k, _)| k == key) {
                put_attr(&mut sim, key, None);
                fine.push(Op::SetAttr { id: id.to_string(), key: key.clone(), value: None });
            }
        }
        if sim.extra_attrs == b.extra_attrs {
            ops.extend(fine);
        } else {
            ops.push(Op::SetAttrs { id: id.to_string(), attrs: b.extra_attrs.clone() });
        }
    }
    if a.extra_children != b.extra_children {
        let feature = |c: &Common, name: &str| {
            c.extra_children.iter().find(|n| n.name == "feature" && n.attr("name") == Some(name)).and_then(|n| n.attr("value").map(str::to_string))
        };
        let content = |c: &Common| c.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.clone());
        let mut sim = a.clone();
        let mut fine = Vec::new();
        let names: Vec<String> =
            a.extra_children.iter().chain(&b.extra_children).filter(|n| n.name == "feature").filter_map(|n| n.attr("name").map(str::to_string)).collect();
        let mut seen = HashSet::new();
        for name in names.into_iter().filter(|n| seen.insert(n.clone())) {
            let value = feature(b, &name);
            if feature(a, &name) != value {
                put_feature(&mut sim, &name, value.clone());
                fine.push(Op::SetFeature { id: id.to_string(), name, value });
            }
        }
        if content(a) != content(b) {
            put_content(&mut sim, content(b));
            fine.push(Op::SetContent { id: id.to_string(), content: content(b) });
        }
        if sim.extra_children == b.extra_children {
            ops.extend(fine);
        } else {
            ops.push(Op::SetExtraChildren { id: id.to_string(), children: b.extra_children.clone() });
        }
    }
}
