//! Views in an import: their contents replace those in the target, and connections and
//! relationships are made to agree again (`ViewImporter`, `SetArchimateReconnectionCommand`).

use std::collections::{HashMap, HashSet};

use crate::compare::ComparedField;
use crate::import_review::{ConflictKind, ConflictOutcome, ImportConflict};
use crate::model::*;
use crate::rules::is_allowed;
use crate::view::referenced_view;

use super::tree::Known;
use super::{each_object, is_concept, item_common_mut, label, update_common, ImportError, Importer};

/// Missing objects a conflict names.
const NAMED: usize = 10;

/// What is not taken over of a view's contents, because it needs something that is not there.
#[derive(Default)]
struct Dropped {
    figures: usize,
    connections: usize,
    needs: Vec<String>,
}

impl Dropped {
    fn needs(&mut self, id: &str) {
        if self.needs.len() < NAMED && !self.needs.iter().any(|n| n == id) {
            self.needs.push(id.to_string());
        }
    }
}

/// The connections that hang together: both ends are figures, or connections that do.
fn standing<'d>(children: &'d [DiagramObject], usable: impl Fn(&Connection) -> bool) -> HashSet<&'d str> {
    let mut stands: HashSet<&str> = HashSet::new();
    let mut waiting: HashMap<&str, Vec<(&'d Connection, &'d str)>> = HashMap::new();
    let mut owners: HashMap<&str, &str> = HashMap::new();
    let mut todo: Vec<(&'d Connection, &'d str)> = Vec::new();
    let mut connections: HashSet<&str> = HashSet::new();
    crate::edit::walk_objects(children, &mut |o| {
        stands.insert(&o.common.id);
        owners.insert(&o.common.id, &o.common.id);
        todo.extend(o.source_connections.iter().filter(|c| usable(c)).map(|c| (c, o.common.id.as_str())));
    });
    while let Some((c, owner)) = todo.pop() {
        if let Some(end) = [c.source.as_str(), c.target.as_str()].into_iter().find(|end| !stands.contains(end)) {
            waiting.entry(end).or_default().push((c, owner));
            continue;
        }
        // It is listed with the figure it starts from, directly or over other connections.
        if owners.get(c.source.as_str()) != Some(&owner) {
            continue;
        }
        let id = c.common.id.as_str();
        stands.insert(id);
        connections.insert(id);
        owners.insert(id, owner);
        todo.extend(waiting.remove(id).unwrap_or_default());
    }
    connections
}

impl<'a> Importer<'a> {
    pub(super) fn import_view(&mut self, folder: usize, item: &'a Item, d: &'a Diagram) -> Result<(), ImportError> {
        let id = d.common.id.as_str();
        let choices = self.choices;
        let name = label(&d.common.name, "View");
        if self.missing.contains(id) || choices.rejects(id) {
            return Ok(());
        }
        let exists = self.check_class(id, "ArchimateDiagramModel")?;
        if exists && !self.opts.update {
            self.info(format!("View not updated: '{name}'"));
            return Ok(());
        }
        let draw = !(exists && choices.drawings.contains(id));
        let mut children = if draw { d.children.clone() } else { Vec::new() };
        if choices.lenient {
            self.drop_missing(item, &mut children);
        } else {
            // Concepts shown must exist in the target.
            let mut missing = None;
            crate::edit::walk_objects(&children, &mut |o| {
                let shown = o.archimate_element.iter().chain(o.source_connections.iter().filter_map(|c| c.archimate_relationship.as_ref()));
                missing = missing.take().or_else(|| shown.into_iter().find(|c| !self.tree.known.contains_key(c.as_str())).cloned());
            });
            if let Some(missing) = missing {
                return Err(ImportError::MissingConcept(missing));
            }
        }
        self.copy_images(d, &mut children);
        if draw {
            self.tree.add_drawn(&d.children);
        }
        let at = if exists { self.tree.item(id).expect("a known view") } else { self.add(folder, item)? };
        if let Item::Diagram(t) = &mut self.tree.items[at as usize].item {
            if exists && !choices.keeps(id, ComparedField::Viewpoint, None) {
                t.viewpoint = d.viewpoint.clone();
            }
            // `createChildren`: the whole content is replaced (old objects are discarded).
            if draw {
                t.children = children;
            }
        }
        if exists {
            let target = item_common_mut(&mut self.tree.items[at as usize].item).expect("a view");
            update_common(target, &d.common, |field, key| choices.keeps(id, field, key));
        }
        self.info(format!("View {}: '{name}'", if exists { "synchronized" } else { "added" }));
        if exists {
            self.place(at, folder)?;
        }
        if draw {
            self.redrawn.insert(at);
            self.reconnect_view_relationships(at);
        }
        Ok(())
    }

    /// Bring in the images `children` (what comes in of `d`) show, and their paths there.
    fn copy_images(&mut self, d: &'a Diagram, children: &mut [DiagramObject]) {
        let mut used: HashSet<String> = HashSet::new();
        crate::edit::walk_objects(children, &mut |o| {
            used.extend(o.common.extra_attrs.iter().filter(|(k, _)| k == "imagePath").map(|(_, path)| path.clone()));
        });
        let mut paths: HashMap<&'a str, String> = HashMap::new();
        crate::edit::walk_objects(&d.children, &mut |o: &'a DiagramObject| {
            if let Some((_, path)) = o.common.extra_attrs.iter().find(|(k, path)| k == "imagePath" && used.contains(path)) {
                paths.entry(path).or_insert_with(|| self.copy_image(path));
            }
        });
        paths.retain(|old, new| old != new);
        if !paths.is_empty() {
            each_object(children, &mut |o| {
                for (_, path) in o.common.extra_attrs.iter_mut().filter(|(k, _)| k == "imagePath") {
                    if let Some(new) = paths.get(path.as_str()) {
                        *path = new.clone();
                    }
                }
            });
        }
    }

    /// Take out what shows or refers to something the target will not have: figures with all in
    /// them, connections with all that hang on them.
    fn drop_missing(&mut self, view: &Item, children: &mut Vec<DiagramObject>) {
        let mut dropped = Dropped::default();
        self.drop_figures(children, &mut dropped);
        let total = |list: &[DiagramObject]| {
            let mut n = 0;
            crate::edit::walk_objects(list, &mut |o| n += o.source_connections.len());
            n
        };
        let shown = |c: &Connection| {
            let relationship = |r: &str| self.arrives(r, |i| matches!(i, Item::Relationship(_)));
            c.archimate_relationship.as_deref().is_none_or(relationship)
        };
        let stands: HashSet<String> = standing(children, shown).into_iter().map(str::to_string).collect();
        if stands.len() < total(children) {
            let mut figures: HashSet<String> = HashSet::new();
            crate::edit::walk_objects(children, &mut |o| {
                figures.insert(o.common.id.clone());
            });
            each_object(children, &mut |o| {
                o.source_connections.retain(|c| {
                    let stays = stands.contains(&c.common.id);
                    if !stays {
                        dropped.connections += 1;
                        let ends = [&c.source, &c.target].into_iter().filter(|end| !figures.contains(*end) && !stands.contains(*end));
                        match c.archimate_relationship.as_ref().filter(|_| !shown(c)) {
                            Some(r) => dropped.needs(r),
                            None => ends.for_each(|end| dropped.needs(end)),
                        }
                    }
                    stays
                });
            });
        }
        // The connections that end at each object are those that say so.
        let mut targets: HashMap<String, String> = HashMap::new();
        crate::edit::walk_objects(children, &mut |o| targets.extend(o.source_connections.iter().map(|c| (c.common.id.clone(), c.target.clone()))));
        let tidy = |id: &str, list: &mut Vec<String>| {
            let mut met = HashSet::new();
            list.retain(|c| targets.get(c).is_some_and(|t| t == id) && met.insert(c.clone()));
        };
        each_object(children, &mut |o| {
            tidy(&o.common.id, &mut o.target_connections);
            for c in &mut o.source_connections {
                tidy(&c.common.id, &mut c.target_connections);
            }
        });
        if dropped.figures + dropped.connections > 0 {
            let mut conflict = ImportConflict::of(ConflictKind::DanglingReference, ConflictOutcome::PartsLeftOut, view);
            conflict.parts = (dropped.figures + dropped.connections) as u32;
            for id in &dropped.needs {
                conflict = conflict.needing(id, self.source.name(id));
            }
            self.conflicts.push(conflict);
        }
    }

    fn drop_figures(&self, list: &mut Vec<DiagramObject>, dropped: &mut Dropped) {
        list.retain_mut(|o| {
            let element = |e: &str| self.arrives(e, |i| matches!(i, Item::Element(_)));
            let view = |v: &str| self.arrives(v, |i| matches!(i, Item::Diagram(_)));
            let needs = match (&o.archimate_element, referenced_view(o)) {
                (Some(e), _) if !element(e) => Some(e.as_str()),
                (_, Some(v)) if !view(v) => Some(v),
                // A figure of an element without one.
                (None, _) if o.kind == "DiagramObject" => Some(""),
                _ => None,
            };
            if let Some(id) = needs {
                if !id.is_empty() {
                    dropped.needs(id);
                }
                crate::edit::walk_objects(std::slice::from_ref(o), &mut |o| {
                    dropped.figures += 1;
                    dropped.connections += o.source_connections.len();
                });
                return false;
            }
            self.drop_figures(&mut o.children, dropped);
            true
        });
    }

    /// `DiagramModelArchimateConnection.reconnect()`: connecting sets the relationship's ends to
    /// the concepts of the connection's nodes.
    fn reconnect_view_relationships(&mut self, view: u32) {
        let Item::Diagram(d) = &self.tree.items[view as usize].item else { return };
        let mut node_concept: HashMap<&str, &str> = HashMap::new();
        let mut connections = Vec::new();
        crate::edit::walk_objects(&d.children, &mut |o| {
            node_concept.extend(o.archimate_element.as_deref().map(|e| (o.common.id.as_str(), e)));
            for c in &o.source_connections {
                if let Some(r) = &c.archimate_relationship {
                    connections.push((r.as_str(), c.source.as_str(), c.target.as_str()));
                    node_concept.insert(&c.common.id, r);
                }
            }
        });
        let mut changes: Vec<(u32, String, String)> = Vec::new();
        for (relationship, source, target) in connections {
            let (Some(source), Some(target)) = (node_concept.get(source), node_concept.get(target)) else { continue };
            let Some(at) = self.tree.item(relationship) else { continue };
            changes.push((at, source.to_string(), target.to_string()));
        }
        for (at, source, target) in changes {
            let Some(r) = self.tree.relationship(at).filter(|r| r.source != source || r.target != target) else { continue };
            let (id, choices) = (r.common.id.as_str(), self.choices);
            let kept = |field, now: &str, new: &str| now != new && choices.keeps(id, field, None);
            if choices.rejects(id) || kept(ComparedField::Source, &r.source, &source) || kept(ComparedField::Target, &r.target, &target) {
                continue; // The connection follows the relationship then.
            }
            if choices.lenient {
                let kind = |end: &str| match self.tree.concept(end) {
                    Some(kind) => kind,
                    None => self.source.items.get(end).filter(|(_, i)| is_concept(i)).map_or("", |(_, i)| super::item_kind(i)),
                };
                if !is_allowed(kind(&source), kind(&target), &r.kind) {
                    continue;
                }
            }
            let name = label(&r.common.name, &r.kind);
            self.warn(format!("Relationship '{name}' now connects '{source}' to '{target}'"));
            self.give_ends(at, source, target);
        }
    }

    /// `SetArchimateReconnectionCommand`: connections whose node no longer shows the
    /// relationship's end move to the first object in the view that does, or are removed.
    pub(super) fn reconnect_pass(&mut self) {
        // With a review only what this import touched: rejecting everything changes nothing.
        let touched: Option<HashSet<String>> =
            self.choices.lenient.then(|| self.related().into_iter().map(|(at, _)| self.tree.items[at as usize].id().to_string()).collect());
        for view in 0..self.tree.items.len() as u32 {
            let known = &self.tree.known;
            let Item::Diagram(d) = &self.tree.items[view as usize].item else { continue };
            let asked = touched.as_ref().filter(|_| !self.redrawn.contains(&view));
            let ends = |r: &str| match known.get(r) {
                Some(Known::Item(i)) => self.tree.relationship(*i).map(|r| (r.source.as_str(), r.target.as_str())),
                _ => None,
            };
            let plan = Reconnection::find(&d.children, |r| ends(r).filter(|_| asked.is_none_or(|t| t.contains(r))));
            if plan.is_empty() {
                continue;
            }
            let name = d.common.name.clone().unwrap_or_default();
            for (c, source_end) in &plan.moved {
                let end = if *source_end { "source" } else { "target" };
                self.warn(format!("Connection {end} of '{c}' changed in View '{name}'"));
            }
            for c in &plan.removed {
                self.warn(format!("Connection '{}' removed from View '{name}'", c.1));
            }
            if let Item::Diagram(d) = &mut self.tree.items[view as usize].item {
                plan.run(&mut d.children);
            }
        }
    }
}

/// What the connections of one view need to agree with their relationships.
#[derive(Default)]
struct Reconnection {
    /// The connection, and whether its source moved (else its target), in order.
    moved: Vec<(String, bool)>,
    /// The connection and its name.
    removed: Vec<(String, String)>,
    /// Every connection in order, with its ends afterwards.
    ends: Vec<(String, String, String)>,
}

impl Reconnection {
    fn find<'d>(children: &'d [DiagramObject], ends_of: impl Fn(&str) -> Option<(&'d str, &'d str)>) -> Self {
        let mut shows: HashMap<&str, &str> = HashMap::new();
        let mut first_showing: HashMap<&str, &str> = HashMap::new();
        let mut connections: Vec<&'d Connection> = Vec::new();
        crate::edit::walk_objects(children, &mut |o| {
            let mut show = |object: &'d str, concept: &'d str| {
                shows.entry(object).or_insert(concept);
                first_showing.entry(concept).or_insert(object);
            };
            if let Some(e) = &o.archimate_element {
                show(&o.common.id, e);
            }
            for c in &o.source_connections {
                if let Some(r) = &c.archimate_relationship {
                    show(&c.common.id, r);
                }
                connections.push(c);
            }
        });
        let mut out = Reconnection::default();
        for c in connections {
            let id = &c.common.id;
            let (mut source, mut target) = (c.source.as_str(), c.target.as_str());
            if let Some((rs, rt)) = c.archimate_relationship.as_deref().and_then(&ends_of) {
                let mut gone = false;
                for (end, want, is_source) in [(&mut source, rs, true), (&mut target, rt, false)] {
                    if shows.get(*end) != Some(&want) {
                        match first_showing.get(want).filter(|o| **o != id) {
                            Some(o) => {
                                *end = o;
                                out.moved.push((id.clone(), is_source));
                            }
                            None => gone = true,
                        }
                    }
                }
                if gone {
                    out.removed.push((id.clone(), c.common.name.clone().unwrap_or_default()));
                }
            }
            out.ends.push((id.clone(), source.to_string(), target.to_string()));
        }
        out
    }

    fn is_empty(&self) -> bool {
        self.moved.is_empty() && self.removed.is_empty()
    }

    fn run(self, children: &mut [DiagramObject]) {
        let ends: HashMap<&str, (&str, &str)> = self.ends.iter().map(|(c, s, t)| (c.as_str(), (s.as_str(), t.as_str()))).collect();
        // What hangs on a removed connection goes with it.
        let mut hanging: HashMap<&str, Vec<&str>> = HashMap::new();
        for (c, s, t) in &self.ends {
            for end in [s, t].into_iter().filter(|end| ends.contains_key(end.as_str())) {
                hanging.entry(end).or_default().push(c);
            }
        }
        let mut removed: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = self.removed.iter().map(|(c, _)| c.as_str()).collect();
        // The figure each connection starts from, directly or over other connections.
        // `None`: from itself.
        let mut owners: HashMap<&str, Option<&str>> = HashMap::new();
        for (c, _, _) in &self.ends {
            let (mut way, mut last) = (Vec::new(), c.as_str());
            let owner = loop {
                match (owners.get(last), ends.get(last)) {
                    (Some(owner), _) => break *owner,
                    (_, None) => break Some(last),
                    (_, Some((source, _))) => {
                        owners.insert(last, None);
                        way.push(last);
                        last = source;
                    }
                }
            };
            owners.extend(way.into_iter().map(|x| (x, owner)));
            if owner.is_none() {
                todo.push(c);
            }
        }
        while let Some(c) = todo.pop() {
            if removed.insert(c) {
                todo.extend(hanging.get(c).into_iter().flatten());
            }
        }

        let moved: HashSet<&str> = self.moved.iter().map(|(c, _)| c.as_str()).collect();
        let mut elsewhere: HashMap<&str, Connection> = HashMap::new();
        let leaves = |c: &String| !moved.contains(c.as_str()) && !removed.contains(c.as_str());
        each_object(children, &mut |o| {
            let me = o.common.id.clone();
            o.target_connections.retain(leaves);
            for mut c in std::mem::take(&mut o.source_connections) {
                let Some((id, _)) = ends.get_key_value(c.common.id.as_str()) else { continue };
                if removed.contains(id) {
                    continue;
                }
                let (source, target) = ends[id];
                (c.source, c.target) = (source.to_string(), target.to_string());
                c.target_connections.retain(leaves);
                if owners[id] == Some(me.as_str()) {
                    o.source_connections.push(c);
                } else {
                    elsewhere.insert(id, c);
                }
            }
        });
        // Behind what is there, in order.
        let mut arriving: HashMap<&str, Vec<Connection>> = HashMap::new();
        let mut incoming: HashMap<&str, Vec<String>> = HashMap::new();
        for (c, _, target) in &self.ends {
            if let (Some(connection), Some(owner)) = (elsewhere.remove(c.as_str()), owners[c.as_str()]) {
                arriving.entry(owner).or_default().push(connection);
            }
            if moved.contains(c.as_str()) && !removed.contains(c.as_str()) {
                incoming.entry(target).or_default().push(c.clone());
            }
        }
        each_object(children, &mut |o| {
            o.source_connections.extend(arriving.remove(o.common.id.as_str()).unwrap_or_default());
            o.target_connections.extend(incoming.remove(o.common.id.as_str()).unwrap_or_default());
            for c in &mut o.source_connections {
                c.target_connections.extend(incoming.remove(c.common.id.as_str()).unwrap_or_default());
            }
        });
    }
}
