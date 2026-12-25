//! Applying a patch to the model as it is: each op resolved against it, then everything that would refer
//! to something missing taken out (see `patch.rs`).

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::xml::Node;

use super::check::check_kept;
use super::lists::{merge_attrs, merge_insert, merge_nodes, merge_properties, pick};
use super::*;

/// Folders in folders and figures in figures: at most this deep. A stored transaction is JSON,
/// whose reader stops at 128 levels, and walks over the model are recursive.
pub(in crate::edit) const MAX_DEPTH: usize = 20;
/// The same in a model that is not shared, where a file may nest deeper: as deep as the reader of
/// the working copy's log (JSON, two levels each) can follow.
pub(super) const MAX_DEPTH_ALONE: usize = 50;
/// Connections on connections: longer chains are left out.
const MAX_CHAIN: usize = 20;
/// Passes over a patch until nothing it inserts refers to something missing (normally one or two).
const MAX_PASSES: usize = 8;

/// One op of a patch, with the value before it.
#[derive(Debug, Clone)]
pub(super) struct Step {
    pub op: Op,
    pub before: Option<Op>,
}

/// What a patch came to on the model as it is.
pub(super) struct Merged {
    pub applied: Vec<Op>,
    pub inverses: Vec<Op>,
    /// The objects it could not change or insert, because they or what they need are gone.
    pub left_out: BTreeSet<String>,
}

/// One pass over a patch.
struct Merge<'e> {
    ed: &'e mut Editor,
    /// It comes from a client or a script: refuse what a diff would not do to this model.
    checked: bool,
    /// How deep a checked patch may nest folders and figures.
    max_depth: usize,
    /// Objects not to insert (or relationships not to give other ends): they need something
    /// that is missing, as an earlier pass found.
    skip: &'e HashSet<String>,
    /// Objects the patch takes out and puts in again.
    again: &'e HashSet<String>,
    applied: Vec<Op>,
    inverses: Vec<Op>,
    left_out: BTreeSet<String>,
    inserted: HashSet<String>,
    /// Relationships that got other ends.
    ended: HashSet<String>,
    /// Concepts whose `profiles` the patch may set.
    profiled: Vec<String>,
    /// What was taken out, as it was then.
    removed: HashMap<String, Op>,
    /// Views in which figures or connections came, went or moved.
    views: HashSet<String>,
    /// The model's specializations at the start.
    profiles: Vec<String>,
}

fn profile_ids(m: &Model) -> Vec<String> {
    m.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| n.attr("id").map(str::to_string)).collect()
}

/// Levels of containers in `list`.
fn height<T>(list: &[T], children: fn(&T) -> &Vec<T>) -> usize {
    list.iter().map(|x| 1 + height(children(x), children)).max().unwrap_or(0)
}

/// Does connection `id` start or end on itself, directly or over others, or over too long a chain?
fn on_itself(at: Indexed, id: &str) -> bool {
    let ends = |c: &str| at.connection(c).map(|(_, _, c)| (c.source.as_str(), c.target.as_str()));
    let mut todo: Vec<(&str, usize)> = ends(id).into_iter().flat_map(|(s, t)| [(s, 1), (t, 1)]).collect();
    let mut seen = HashSet::new();
    while let Some((x, depth)) = todo.pop() {
        if x == id || depth > MAX_CHAIN || seen.len() > 4 * MAX_CHAIN {
            return true;
        }
        if seen.insert(x) {
            todo.extend(ends(x).into_iter().flat_map(|(s, t)| [(s, depth + 1), (t, depth + 1)]));
        }
    }
    false
}

impl<'e> Merge<'e> {
    fn new(ed: &'e mut Editor, checked: Option<usize>, skip: &'e HashSet<String>, again: &'e HashSet<String>) -> Self {
        let profiles = profile_ids(&ed.model);
        Merge {
            ed,
            checked: checked.is_some(),
            max_depth: checked.unwrap_or(usize::MAX),
            skip,
            again,
            applied: Vec::new(),
            inverses: Vec::new(),
            left_out: BTreeSet::new(),
            inserted: HashSet::new(),
            ended: HashSet::new(),
            profiled: Vec::new(),
            removed: HashMap::new(),
            views: HashSet::new(),
            profiles,
        }
    }

    fn at(&self) -> Indexed<'_> {
        self.ed.indexed()
    }

    /// Apply `op`; one that changes nothing is not kept.
    fn run(&mut self, op: Op) -> Result<(), EditError> {
        let inverse = apply(&mut self.ed.model, &mut self.ed.index, op.clone())?;
        if inverse == op {
            return Ok(());
        }
        match &inverse {
            Op::InsertConnection { connection, .. } => {
                self.removed.insert(connection.common.id.clone(), inverse.clone());
            }
            op if is_insert(op) => {
                for shell in shells(op).into_iter().filter(is_insert) {
                    if let Some(id) = subject(&shell).map(|(_, id)| id.to_string()) {
                        self.removed.insert(id, shell);
                    }
                }
            }
            _ => {}
        }
        self.applied.push(op);
        self.inverses.push(inverse);
        Ok(())
    }

    fn roll_back(&mut self) {
        for inv in std::mem::take(&mut self.inverses).into_iter().rev() {
            apply(&mut self.ed.model, &mut self.ed.index, inv).expect("rollback of a just-applied op cannot fail");
        }
    }

    fn leave(&mut self, id: &str) {
        self.left_out.insert(id.to_string());
    }

    /// Apply `op` to `id`, or leave it out if that (or what it needs) is not there.
    fn run_or_leave(&mut self, id: &str, op: Op) -> bool {
        let done = self.run(op).is_ok();
        if !done {
            self.leave(id);
        }
        done
    }

    /// Figures or connections change in the view `id` is, or is on.
    fn touch_view(&mut self, id: &str) {
        let at = self.at();
        let view = if at.kind(id) == Some(Kind::Diagram) { Some(id.to_string()) } else { at.diagram_of(id).map(|d| d.common.id.clone()) };
        self.views.extend(view);
    }

    /// Refuse a patch that puts something `height` levels high into `parent` when that nests too
    /// deep (figures in figures, folders in folders).
    fn check_depth(&self, parent: &str, height: usize) -> Result<(), EditError> {
        let at = self.at();
        let kind = at.kind(parent).filter(|k| matches!(k, Kind::Folder | Kind::Object));
        let mut depth = height;
        let mut cur = Some(parent);
        while let Some(c) = cur.filter(|c| kind.is_some() && at.kind(c) == kind) {
            depth += 1;
            cur = at.parent(c);
        }
        if depth > self.max_depth {
            return Err(invalid(format!("nested more than {} levels deep", self.max_depth)));
        }
        Ok(())
    }

    fn is_top_folder(&self, id: &str) -> bool {
        self.at().parent(id) == Some(self.ed.model.common.id.as_str())
    }

    /// Does `item` belong into the top-level folder that `folder` is in?
    fn takes(&self, folder: &str, item: &Item) -> bool {
        let kind = self.ed.top_of(folder).and_then(|f| f.kind.as_deref()).unwrap_or_default();
        match item {
            Item::Element(_) => kind != FOLDER_RELATIONS && kind != catalog::FOLDER_DIAGRAMS,
            Item::Relationship(_) => kind == FOLDER_RELATIONS,
            Item::Diagram(_) | Item::Other(_) => kind == catalog::FOLDER_DIAGRAMS,
        }
    }

    fn step(&mut self, step: Step) -> Result<(), EditError> {
        let Step { op, before } = step;
        match op {
            op if is_insert(&op) => return self.insert(op, before),
            Op::RemoveItem { ref id } | Op::RemoveFolder { ref id } | Op::RemoveObject { ref id } | Op::RemoveConnection { ref id } => {
                let id = id.clone();
                if !self.skip.contains(&id) {
                    self.remove(&id, op)?;
                }
            }
            Op::MoveItem { ref id, ref folder, .. } => {
                let id = id.clone();
                let same_top = self.ed.top_of(&id).map(|f| &f.common.id) == self.ed.top_of(folder).map(|f| &f.common.id);
                if same_top || !self.checked || self.at().item(&id).is_some_and(|item| self.takes(folder, item)) {
                    self.run_or_leave(&id, op);
                } else {
                    self.leave(&id);
                }
            }
            Op::MoveFolder { ref id, ref parent, .. } => {
                let id = id.clone();
                if self.checked && (self.is_top_folder(&id) || *parent == self.ed.model.common.id) {
                    return Err(invalid("the top-level folders stay where they are"));
                }
                let height = self.at().folder(&id).map_or(1, |f| height(&f.folders, |f| &f.folders) + 1);
                self.check_depth(parent, height)?;
                self.run_or_leave(&id, op);
            }
            Op::MoveObject { ref id, ref parent, .. } => {
                let id = id.clone();
                let height = self.at().object(&id).map_or(1, |(_, o)| height(&o.children, |o| &o.children) + 1);
                self.check_depth(parent, height)?;
                self.touch_view(&id);
                self.touch_view(parent);
                self.run_or_leave(&id, op);
            }
            Op::SetProperties { id, properties } => {
                let merged = self.at().common(&id).map(|c| &c.properties).map(|now| match &before {
                    Some(Op::SetProperties { properties: before, .. }) => merge_properties(before, &properties, now),
                    _ => properties.clone(),
                });
                match merged {
                    Some(properties) => drop(self.run_or_leave(&id.clone(), Op::SetProperties { id, properties })),
                    None => self.leave(&id),
                }
            }
            Op::SetAttrs { id, attrs } => {
                let merged = self.at().common(&id).map(|c| &c.extra_attrs).map(|now| match &before {
                    Some(Op::SetAttrs { attrs: before, .. }) => merge_attrs(before, &attrs, now),
                    _ => attrs.clone(),
                });
                match merged {
                    Some(attrs) => {
                        self.check_set(&id, &attrs, &[])?;
                        self.profiled.push(id.clone());
                        self.set_attrs(&id.clone(), &attrs.clone(), Op::SetAttrs { id, attrs });
                    }
                    None => self.leave(&id),
                }
            }
            Op::SetAttr { id, key, value } => {
                self.check_set(&id, &[(key.clone(), String::new())], &[])?;
                if key == "profiles" {
                    self.profiled.push(id.clone());
                }
                let set: Vec<(String, String)> = value.iter().map(|v| (key.clone(), v.clone())).collect();
                self.set_attrs(&id.clone(), &set, Op::SetAttr { id, key, value });
            }
            Op::SetExtraChildren { id, children } => {
                let merged = self.at().common(&id).map(|c| &c.extra_children).map(|now| match &before {
                    Some(Op::SetExtraChildren { children: before, .. }) => merge_nodes(before, &children, now),
                    _ => children.clone(),
                });
                match merged {
                    Some(children) => {
                        self.check_set(&id, &[], &children)?;
                        self.run_or_leave(&id.clone(), Op::SetExtraChildren { id, children });
                    }
                    None => self.leave(&id),
                }
            }
            Op::SetTargetConnections { id, ids } => {
                let at = self.at();
                let now = match at.kind(&id) {
                    Some(Kind::Object) => at.object(&id).map(|(_, o)| &o.target_connections),
                    Some(Kind::Connection) => at.connection(&id).map(|(_, _, c)| &c.target_connections),
                    _ => None,
                };
                // The patch says the order; which connections end here is what the model says.
                let merged = now.map(|now| {
                    let ends_here = |c: &str| at.connection(c).is_some_and(|(_, _, c)| c.target == id);
                    let mut listed = HashSet::new();
                    let mut list: Vec<String> = ids.into_iter().filter(|c| ends_here(c) && listed.insert(c.clone())).collect();
                    list.extend(now.iter().filter(|c| !listed.contains(*c)).cloned());
                    list
                });
                match merged {
                    Some(ids) => drop(self.run_or_leave(&id.clone(), Op::SetTargetConnections { id, ids })),
                    None => self.leave(&id),
                }
            }
            Op::SetEnds { id, source, target } => {
                let merged = self.at().relationship(&id).filter(|_| !self.skip.contains(&id)).map(|now| match &before {
                    Some(Op::SetEnds { source: s, target: t, .. }) => (pick(s, &source, &now.source), pick(t, &target, &now.target)),
                    _ => (source, target),
                });
                match merged {
                    Some((source, target)) => {
                        if self.run_or_leave(&id, Op::SetEnds { id: id.clone(), source, target }) {
                            self.ended.insert(id);
                        }
                    }
                    None => self.leave(&id),
                }
            }
            // Someone else's image has this path by now: it stays.
            Op::SetImage { ref path, bytes: Some(_) } if self.checked && self.ed.model.images.contains_key(path) => {}
            Op::SetImage { .. } | Op::SetModelVersion { .. } | Op::SetPurpose { .. } => self.run(op)?,
            Op::SetBounds { ref id, .. }
            | Op::SetName { ref id, .. }
            | Op::SetDocumentation { ref id, .. }
            | Op::SetViewpoint { ref id, .. }
            | Op::SetContent { ref id, .. }
            | Op::SetBendpoints { ref id, .. }
            | Op::SetFeature { ref id, .. } => {
                self.run_or_leave(&id.clone(), op);
            }
            _ => return Err(invalid("an operation that is not part of a patch")),
        }
        Ok(())
    }

    fn check_set(&self, id: &str, attrs: &[(String, String)], children: &[Node]) -> Result<(), EditError> {
        match self.at().kind(id).filter(|_| self.checked) {
            Some(kind) => check_kept(kind, attrs, children),
            None => Ok(()),
        }
    }

    /// Run `op`, which sets `attrs` on `id`; not if it would make a view reference refer to a view
    /// that is gone.
    fn set_attrs(&mut self, id: &str, attrs: &[(String, String)], op: Op) {
        let at = self.at();
        let reference = at.object(id).is_some_and(|(_, o)| o.kind == "DiagramModelReference");
        if reference && attrs.iter().any(|(k, v)| k == "model" && at.kind(v) != Some(Kind::Diagram)) {
            self.leave(id);
        } else {
            self.run_or_leave(id, op);
        }
    }

    /// Take out `id`, if it is still there. What refers to it is dealt with at the end
    /// ([`Merge::dangling`]): the patch may put it in again.
    fn remove(&mut self, id: &str, op: Op) -> Result<(), EditError> {
        let kind = self.at().kind(id);
        match op {
            Op::RemoveItem { .. } if matches!(kind, Some(Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other)) => self.run(op),
            Op::RemoveFolder { .. } if kind == Some(Kind::Folder) => {
                if self.checked && self.is_top_folder(id) {
                    return Err(invalid("the top-level folders stay"));
                }
                self.run(op)
            }
            Op::RemoveConnection { .. } if kind == Some(Kind::Connection) => {
                self.touch_view(id);
                self.run(op)
            }
            Op::RemoveObject { .. } if kind == Some(Kind::Object) => {
                self.touch_view(id);
                let Some((d, o)) = self.at().object(id) else { return Ok(()) };
                let (mut again, mut connections) = (false, Vec::new());
                walk_objects(std::slice::from_ref(o), &mut |o| {
                    again |= self.again.contains(&o.common.id);
                    connections.extend(o.source_connections.iter().map(|c| c.common.id.clone()));
                });
                let ops = if again {
                    // It comes back: what is attached to it stays, but for its own connections.
                    connections.into_iter().map(|id| Op::RemoveConnection { id }).chain([op]).collect()
                } else {
                    view_removal_ops(d, |o| o.common.id == id, |_| false)
                };
                ops.into_iter().try_for_each(|op| self.run(op))
            }
            _ => Ok(()),
        }
    }

    fn insert(&mut self, op: Op, before: Option<Op>) -> Result<(), EditError> {
        let Some(id) = subject(&op).map(|(_, id)| id.to_string()) else { return Err(invalid("an object without an id")) };
        // Taken out above to be put in again: if it was not there, someone deleted it.
        let deleted = before.is_some() && !self.removed.contains_key(&id);
        if self.skip.contains(&id) || (deleted && self.at().kind(&id).is_none()) {
            self.leave(&id);
            return Ok(());
        }
        if self.at().kind(&id).is_some() {
            // Already there: the same import by someone else, or this one coming a second time.
            return Ok(());
        }
        let mut op = match (&before, self.removed.get(&id)) {
            (Some(before), Some(now)) => merge_insert(before, op, now),
            _ => op,
        };
        match &mut op {
            Op::InsertItem { folder, index, item } => {
                let concept = match &*item {
                    Item::Element(e) => Some((&e.common, catalog::element_type(&e.kind).map_or("", |t| t.folder))),
                    Item::Relationship(r) => Some((&r.common, FOLDER_RELATIONS)),
                    _ => None,
                };
                if concept.is_some_and(|(c, _)| c.extra_attrs.iter().any(|(k, _)| k == "profiles")) {
                    self.profiled.push(id.clone());
                }
                if self.checked && self.at().folder(folder).is_some() && !self.takes(folder, item) {
                    // In a folder of another type: into the one for its type instead.
                    match self.ed.top_folder(concept.map_or(catalog::FOLDER_DIAGRAMS, |(_, folder)| folder)) {
                        Ok(own) => (*folder, *index) = (own, None),
                        Err(_) => {
                            self.leave(&id);
                            return Ok(());
                        }
                    }
                }
            }
            Op::InsertFolder { parent, .. } => {
                if self.checked && *parent == self.ed.model.common.id {
                    return Err(invalid("a new top-level folder"));
                }
                self.check_depth(parent, 1)?;
            }
            Op::InsertObject { parent, .. } => {
                self.check_depth(parent, 1)?;
                self.touch_view(parent);
            }
            Op::InsertConnection { owner, connection, .. } => {
                // It belongs to the figure its source is (or is on) now.
                if let Some(now) = connection_owner(self.at(), &connection.source) {
                    *owner = now;
                }
                let at = self.ed.indexed();
                connection.target_connections.retain(|c| at.connection(c).is_some_and(|(_, _, c)| c.target == id));
                self.touch_view(owner);
            }
            _ => {}
        }
        if self.run_or_leave(&id, op) {
            self.inserted.insert(id);
        }
        Ok(())
    }

    // ── what refers to something missing ──

    /// The ops that remove everything that refers to something this pass left missing, with Archi's
    /// cascade, and the ids of all they remove. Only what this pass touched is looked at: a
    /// reference that was broken before stays as it is.
    fn dangling(&self) -> (Vec<Op>, HashSet<String>) {
        let at = self.at();
        let gone: HashSet<&str> = self.removed.keys().map(String::as_str).filter(|id| at.kind(id).is_none()).collect();
        let mut dead: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = gone.iter().copied().collect();
        for id in self.inserted.iter().chain(&self.ended).map(String::as_str) {
            if self.is_broken(id) && dead.insert(id) {
                todo.push(id);
            }
        }
        // Relationships of missing concepts, recursively, and what shows any of them.
        while let Some(id) = todo.pop() {
            for r in at.outgoing(id).chain(at.incoming(id)) {
                if at.kind(r).is_some() && dead.insert(r) {
                    todo.push(r);
                }
            }
            dead.extend(at.shown_by(id).filter(|s| at.kind(s).is_some()));
        }
        // References to missing views.
        if self.removed.iter().any(|(id, op)| matches!(op, Op::InsertItem { item: Item::Diagram(_), .. }) && gone.contains(id.as_str())) {
            for d in at.model.diagrams() {
                walk_objects(&d.children, &mut |o| {
                    if crate::view::referenced_view(o).is_some_and(|v| gone.contains(v)) {
                        dead.insert(&o.common.id);
                    }
                });
            }
        }

        // In the views: with their contents and every connection attached.
        let mut views: HashSet<&str> = self.views.iter().map(String::as_str).filter(|v| at.diagram(v).is_some()).collect();
        views.extend(dead.iter().filter_map(|id| at.diagram_of(id)).map(|d| d.common.id.as_str()));
        views.extend(self.ended.iter().flat_map(|r| at.shown_by(r)).filter_map(|c| at.diagram_of(c)).map(|d| d.common.id.as_str()));
        let mut ops = Vec::new();
        let mut ids = HashSet::new();
        for d in at.in_model_order(views.into_iter()).into_iter().filter_map(|v| at.diagram(v)) {
            let mut on_view = HashSet::new();
            walk_objects(&d.children, &mut |o| {
                on_view.insert(o.common.id.as_str());
                on_view.extend(o.source_connections.iter().map(|c| c.common.id.as_str()));
            });
            let missing_end =
                |c: &Connection, end: &str| !on_view.contains(end) && (self.inserted.contains(&c.common.id) || gone.contains(end) || at.kind(end).is_some());
            let removals = view_removal_ops(
                d,
                |o| dead.contains(o.common.id.as_str()),
                |c| dead.contains(c.common.id.as_str()) || missing_end(c, &c.source) || missing_end(c, &c.target) || self.shows_old_ends(c),
            );
            for op in &removals {
                match op {
                    Op::RemoveObject { id } => walk_objects(at.object(id).map(|(_, o)| std::slice::from_ref(o)).unwrap_or_default(), &mut |o| {
                        ids.insert(o.common.id.clone());
                    }),
                    Op::RemoveConnection { id } => drop(ids.insert(id.clone())),
                    _ => {}
                }
            }
            ops.extend(removals);
        }
        for id in at.in_model_order(dead.iter().copied().filter(|id| at.kind(id) == Some(Kind::Relationship))) {
            ids.insert(id.to_string());
            ops.push(Op::RemoveItem { id: id.to_string() });
        }
        (ops, ids)
    }

    /// Does an object the patch inserted (or a relationship it gave other ends) refer to something
    /// that is not there, or to itself? A connection's ends are looked at per view.
    fn is_broken(&self, id: &str) -> bool {
        let at = self.at();
        match at.kind(id) {
            Some(Kind::Relationship) => at.relationship_ends(id).is_some_and(|(_, s, t)| !at.is_concept(s) || !at.is_concept(t)),
            Some(Kind::Object) => at.object(id).is_some_and(|(_, o)| {
                o.archimate_element.as_deref().is_some_and(|e| at.kind(e) != Some(Kind::Element))
                    || crate::view::referenced_view(o).is_some_and(|v| at.kind(v) != Some(Kind::Diagram))
            }),
            Some(Kind::Connection) => at.connection(id).is_some_and(|(_, owner, c)| {
                c.archimate_relationship.as_deref().is_some_and(|r| at.kind(r) != Some(Kind::Relationship))
                    || on_itself(at, id)
                    || connection_owner(at, &c.source).as_deref() != Some(owner.common.id.as_str())
            }),
            _ => false,
        }
    }

    /// Does a connection someone else drew show a relationship between its ends before the patch
    /// gave it others? (Changing a relationship by hand takes such a connection off, too.)
    fn shows_old_ends(&self, c: &Connection) -> bool {
        let Some(r) = c.archimate_relationship.as_deref().filter(|r| self.ended.contains(*r) && !self.inserted.contains(&c.common.id)) else {
            return false;
        };
        let at = self.at();
        let concept = |end: &str| match at.kind(end) {
            Some(Kind::Object) => at.object(end).and_then(|(_, o)| o.archimate_element.as_deref()),
            Some(Kind::Connection) => at.connection(end).and_then(|(_, _, c)| c.archimate_relationship.as_deref()),
            _ => None,
        };
        at.relationship(r).is_some_and(|r| concept(&c.source) != Some(&r.source) || concept(&c.target) != Some(&r.target))
    }

    /// Take missing specializations off the concepts: off all that use one this patch removed, and
    /// off those the patch gave one that is gone.
    fn clean_profiles(&mut self) -> Result<(), EditError> {
        let now: HashSet<String> = profile_ids(&self.ed.model).into_iter().collect();
        let gone: Vec<&str> = self.profiles.iter().filter(|p| !now.contains(*p)).map(String::as_str).collect();
        let mut concepts: Vec<String> = if gone.is_empty() { Vec::new() } else { self.ed.profile_users(&gone).into_iter().map(|(id, _)| id).collect() };
        let profiled = std::mem::take(&mut self.profiled);
        let given: HashSet<&String> = profiled.iter().collect();
        concepts.extend(profiled.iter().cloned());
        for id in concepts {
            let Some(attrs) = self.at().common(&id).and_then(|c| specializations::without_missing(c, &now)) else { continue };
            if given.contains(&id) {
                self.leave(&id);
            }
            self.run(Op::SetAttrs { id, attrs })?;
        }
        Ok(())
    }
}

impl Editor {
    /// Run `steps` against the model as it is, all or nothing. Nothing is logged yet. `checked`: they
    /// come from a client or a script, and may nest folders and figures at most this deep.
    pub(super) fn merge(&mut self, steps: &[Step], checked: Option<usize>) -> Result<Merged, EditError> {
        let mut skip: HashSet<String> = HashSet::new();
        let again = steps.iter().filter(|s| s.before.is_some() && is_insert(&s.op)).filter_map(|s| subject(&s.op)).map(|(_, id)| id.to_string()).collect();
        let mut pass = 1;
        loop {
            let mut m = Merge::new(self, checked, &skip, &again);
            let mut result = steps.iter().try_for_each(|s| m.step(s.clone()));
            if result.is_ok() {
                let (ops, ids) = m.dangling();
                let back: Vec<String> = ids.into_iter().filter(|id| m.inserted.contains(id) || m.ended.contains(id)).collect();
                if !back.is_empty() && pass < MAX_PASSES {
                    // Again without what cannot be there, instead of inserting and removing it.
                    m.roll_back();
                    skip.extend(back);
                    pass += 1;
                    continue;
                }
                m.left_out.extend(back);
                result = ops.into_iter().try_for_each(|op| m.run(op)).and_then(|()| m.clean_profiles());
                // Connections that would end at themselves were left out above, relationships were not.
                result = result.and_then(|()| m.ed.check_circles(&m.applied));
            }
            if result.is_ok() && m.applied.is_empty() {
                result = Err(m.left_out.first().map_or(EditError::Empty, |id| EditError::NotFound { id: id.clone() }));
            }
            if let Err(e) = result {
                m.roll_back();
                return Err(e);
            }
            return Ok(Merged { applied: m.applied, inverses: m.inverses, left_out: m.left_out });
        }
    }
}
