//! Archi's Model Importer ("Import Model…"): merge another model into this one.
//! Specification: knowledge/archi-internals/model-importer.md. Oracle:
//! tests/fixtures/exchange/merge-*.archimate (Archi's model importer CLI).
//!
//! Archi builds one compound command while walking the imported model and then executes it; here
//! the walk changes a copy of the target directly, in the same order, and the caller applies the
//! result as one undo step ("Import Model").

use std::collections::HashMap;

use serde::Serialize;

use crate::model::*;
use crate::xml::Node;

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

/// Where an object of the target lives: folder path from `model.folders` (indices).
type FolderPath = Vec<usize>;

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

fn item_kind(item: &Item) -> (&str, &'static str) {
    match item {
        Item::Element(e) => (&e.kind, "element"),
        Item::Relationship(r) => (&r.kind, "relationship"),
        Item::Diagram(_) => ("ArchimateDiagramModel", "view"),
        Item::Other(n) => (n.attr("xsi:type").unwrap_or(""), "other"),
    }
}

fn item_common(item: &Item) -> Option<&Common> {
    match item {
        Item::Element(e) => Some(&e.common),
        Item::Relationship(r) => Some(&r.common),
        Item::Diagram(d) => Some(&d.common),
        Item::Other(_) => None,
    }
}

fn item_common_mut(item: &mut Item) -> Option<&mut Common> {
    match item {
        Item::Element(e) => Some(&mut e.common),
        Item::Relationship(r) => Some(&mut r.common),
        Item::Diagram(d) => Some(&mut d.common),
        Item::Other(_) => None,
    }
}

fn folder_at<'a>(folders: &'a [Folder], path: &[usize]) -> &'a Folder {
    let f = &folders[path[0]];
    if path.len() == 1 {
        f
    } else {
        folder_at(&f.folders, &path[1..])
    }
}

fn folder_at_mut<'a>(folders: &'a mut [Folder], path: &[usize]) -> &'a mut Folder {
    let f = &mut folders[path[0]];
    if path.len() == 1 {
        f
    } else {
        folder_at_mut(&mut f.folders, &path[1..])
    }
}

/// Path of the folder with `id`.
fn find_folder(folders: &[Folder], id: &str) -> Option<FolderPath> {
    for (i, f) in folders.iter().enumerate() {
        if f.common.id == id {
            return Some(vec![i]);
        }
        if let Some(mut p) = find_folder(&f.folders, id) {
            p.insert(0, i);
            return Some(p);
        }
    }
    None
}

/// Folder path and index of the item with `id`.
fn find_item(folders: &[Folder], id: &str) -> Option<(FolderPath, usize)> {
    for (i, f) in folders.iter().enumerate() {
        if let Some(at) = f.items.iter().position(|it| item_common(it).is_some_and(|c| c.id == id)) {
            return Some((vec![i], at));
        }
        if let Some((mut p, at)) = find_item(&f.folders, id) {
            p.insert(0, i);
            return Some((p, at));
        }
    }
    None
}

/// Every id in the model with its class (the `DefaultObjectMatcher` index): folders, concepts,
/// views, diagram objects, connections.
fn class_index(model: &Model) -> HashMap<String, String> {
    let mut out = HashMap::new();
    fn objects(list: &[DiagramObject], out: &mut HashMap<String, String>) {
        for o in list {
            out.insert(o.common.id.clone(), o.kind.clone());
            for c in &o.source_connections {
                out.insert(c.common.id.clone(), c.kind.clone());
            }
            objects(&o.children, out);
        }
    }
    for f in model.all_folders() {
        out.insert(f.common.id.clone(), "Folder".into());
        for item in &f.items {
            let (kind, _) = item_kind(item);
            if let Some(c) = item_common(item) {
                out.insert(c.id.clone(), kind.to_string());
            }
            if let Item::Diagram(d) = item {
                objects(&d.children, &mut out);
            }
        }
    }
    out
}

/// `updateObject` for concepts, views, folders: attributes (name, documentation, all stored
/// attributes except references), properties and features replaced by the imported ones.
fn update_common(target: &mut Common, imported: &Common) {
    target.name = imported.name.clone();
    target.documentation = imported.documentation.clone();
    target.properties = imported.properties.clone();
    let profiles = target.extra_attrs.iter().find(|(k, _)| k == "profiles").cloned();
    target.extra_attrs = imported.extra_attrs.iter().filter(|(k, _)| k != "profiles").cloned().collect();
    if let Some(p) = profiles {
        target.extra_attrs.push(p);
    }
    let features: Vec<Node> = imported.extra_children.iter().filter(|n| n.name == "feature").cloned().collect();
    let mut rest: Vec<Node> = target.extra_children.drain(..).filter(|n| n.name != "feature").collect();
    let mut merged = features;
    merged.append(&mut rest);
    target.extra_children = merged;
}

/// Copy without profile links (they are set after the profiles are imported).
fn clone_concept(item: &Item) -> Item {
    let mut c = item.clone();
    if let Some(common) = item_common_mut(&mut c) {
        common.extra_attrs.retain(|(k, _)| k != "profiles");
    }
    if let Item::Diagram(d) = &mut c {
        d.children.clear();
    }
    c
}

fn profiles(model: &Model) -> impl Iterator<Item = &Node> {
    model.common.extra_children.iter().filter(|n| n.name == "profile")
}

/// Profile key: concept type + lower-case name.
fn profile_key(n: &Node) -> (String, String) {
    (n.attr("conceptType").unwrap_or("").to_string(), n.attr("name").unwrap_or("").to_lowercase())
}

struct Importer<'a> {
    target: Model,
    imported: &'a Model,
    opts: ImportOptions,
    classes: HashMap<String, String>,
    status: Vec<Status>,
    /// Concepts that were added or updated: their profile links follow the imported ones.
    relink_profiles: Vec<String>,
    /// Concepts already imported in this run (relationship ends are imported early).
    done: std::collections::HashSet<String>,
}

pub fn import_model(target: &Model, imported: &Model, opts: ImportOptions) -> Result<(Model, Vec<Status>), ImportError> {
    let opts = ImportOptions { update: opts.update || opts.update_all, ..opts };
    let mut im = Importer {
        classes: class_index(target),
        target: target.clone(),
        imported,
        opts,
        status: Vec::new(),
        relink_profiles: Vec::new(),
        done: Default::default(),
    };
    im.run()?;
    Ok((im.target, im.status))
}

impl Importer<'_> {
    fn info(&mut self, text: String) {
        self.status.push(Status { warn: false, text });
    }

    fn warn(&mut self, text: String) {
        self.status.push(Status { warn: true, text });
    }

    fn check_class(&self, id: &str, kind: &str) -> Result<bool, ImportError> {
        match self.classes.get(id) {
            Some(k) if k != kind => Err(ImportError::ClassMismatch(id.to_string())),
            Some(_) => Ok(true),
            None => Ok(false),
        }
    }

    fn run(&mut self) -> Result<(), ImportError> {
        let imported = self.imported;
        if self.opts.update_all {
            self.target.common.name = imported.common.name.clone();
            self.target.common.documentation = imported.common.documentation.clone();
            self.target.common.properties = imported.common.properties.clone();
            self.target.purpose = imported.purpose.clone();
            let name = imported.common.name.clone().unwrap_or_default();
            self.info(format!("Model synchronized: '{name}'"));
        }
        // eAllContents order: each folder, then its sub-folders (whole subtrees), then its own items.
        for top in &imported.folders {
            self.visit_folder(top, None, top)?;
        }
        self.import_profiles();
        self.relink();
        self.reconnect_pass();
        Ok(())
    }

    fn visit_folder(&mut self, f: &Folder, parent: Option<&Folder>, top: &Folder) -> Result<(), ImportError> {
        self.import_folder(f, parent, top)?;
        for sub in &f.folders {
            self.visit_folder(sub, Some(f), top)?;
        }
        for item in &f.items {
            match item {
                Item::Element(_) | Item::Relationship(_) => self.import_concept(item, f, top)?,
                Item::Diagram(d) => self.import_view(d, item, f, top)?,
                Item::Other(_) => {}
            }
        }
        Ok(())
    }

    /// Target folder for an object whose imported parent is `parent` (`addToParentFolder`):
    /// a user folder by id, a top-level folder by type.
    fn target_parent(&self, parent: &Folder, top: &Folder) -> Option<FolderPath> {
        if parent.kind.is_none() {
            find_folder(&self.target.folders, &parent.common.id)
        } else {
            let kind = top.kind.as_deref();
            self.target.folders.iter().position(|f| f.kind.as_deref() == kind).map(|i| vec![i])
        }
    }

    fn import_folder(&mut self, f: &Folder, parent: Option<&Folder>, top: &Folder) -> Result<(), ImportError> {
        let name = f.common.name.clone().unwrap_or_default();
        let existing = if self.check_class(&f.common.id, "Folder")? {
            find_folder(&self.target.folders, &f.common.id)
        } else if f.kind.is_some() {
            self.target.folders.iter().position(|t| t.kind == f.kind).map(|i| vec![i])
        } else {
            None
        };
        let (path, is_new) = match existing {
            Some(p) => (p, false),
            None => {
                let clone = Folder { common: f.common.clone(), kind: f.kind.clone(), folders: vec![], items: vec![] };
                self.classes.insert(f.common.id.clone(), "Folder".into());
                self.info(format!("Folder added: '{name}'"));
                match parent {
                    // A new top-level folder (the target had none of this type).
                    None => {
                        self.target.folders.push(clone);
                        return Ok(());
                    }
                    Some(p) => {
                        let parent_path = self.target_parent(p, top).ok_or(ImportError::MissingParentFolder)?;
                        let pf = folder_at_mut(&mut self.target.folders, &parent_path);
                        pf.folders.push(clone);
                        let mut path = parent_path;
                        path.push(pf.folders.len() - 1);
                        (path, true)
                    }
                }
            }
        };
        if is_new {
            return Ok(());
        }
        let user = f.kind.is_none();
        if (user && self.opts.update) || (!user && self.opts.update_all) {
            let t = folder_at_mut(&mut self.target.folders, &path);
            update_common(&mut t.common, &f.common);
            t.kind = f.kind.clone();
            self.info(format!("Folder synchronized: '{name}'"));
        } else if user {
            self.info(format!("Folder not updated: '{name}'"));
        }
        // Existing user folders are re-parented on update (`AddFolderCommand`).
        if user && self.opts.update {
            if let Some(p) = parent {
                let parent_path = self.target_parent(p, top).ok_or(ImportError::MissingParentFolder)?;
                self.move_folder(&f.common.id, &parent_path);
            }
        }
        Ok(())
    }

    /// Move a folder to the end of another folder's sub-folders (no-op if it is already there).
    fn move_folder(&mut self, id: &str, parent: &FolderPath) {
        let Some(path) = find_folder(&self.target.folders, id) else { return };
        if path.len() > 1 && path[..path.len() - 1] == parent[..] {
            return;
        }
        if parent.starts_with(&path) {
            return; // would move into itself
        }
        // Paths shift when a folder is removed; ids don't.
        let parent_id = folder_at(&self.target.folders, parent).common.id.clone();
        let (last, up) = path.split_last().unwrap();
        let folder = if up.is_empty() { self.target.folders.remove(*last) } else { folder_at_mut(&mut self.target.folders, up).folders.remove(*last) };
        let parent = find_folder(&self.target.folders, &parent_id).expect("parent outside the moved folder");
        folder_at_mut(&mut self.target.folders, &parent).folders.push(folder);
    }

    /// `addToParentFolder` for a concept or view: append to the target folder (no-op if it is there).
    fn place(&mut self, id: &str, parent: &Folder, top: &Folder, is_relationship: bool) -> Result<(), ImportError> {
        let Some(dest) = self.target_parent(parent, top) else {
            return if is_relationship { Ok(()) } else { Err(ImportError::MissingParentFolder) };
        };
        let dest_id = folder_at(&self.target.folders, &dest).common.id.clone();
        if let Some((path, at)) = find_item(&self.target.folders, id) {
            if path == dest {
                return Ok(());
            }
            let item = folder_at_mut(&mut self.target.folders, &path).items.remove(at);
            let dest = find_folder(&self.target.folders, &dest_id).unwrap();
            folder_at_mut(&mut self.target.folders, &dest).items.push(item);
        }
        Ok(())
    }

    /// Imported parent folder and top-level folder of an imported item.
    fn imported_location(&self, id: &str) -> Option<(&Folder, &Folder)> {
        let (path, _) = find_item(&self.imported.folders, id)?;
        Some((folder_at(&self.imported.folders, &path), &self.imported.folders[path[0]]))
    }

    fn import_concept(&mut self, item: &Item, parent: &Folder, top: &Folder) -> Result<(), ImportError> {
        let (kind, cat) = item_kind(item);
        let common = item_common(item).unwrap();
        let id = common.id.clone();
        let is_rel = cat == "relationship";
        let what = if is_rel { "Relationship" } else { "Element" };
        let name = label(&common.name, kind);
        let exists = self.check_class(&id, kind)?;
        if !exists {
            let clone = clone_concept(item);
            // Into the target folder now; `place` keeps it there.
            let dest = self.target_parent(parent, top);
            let dest = match dest {
                Some(d) => d,
                None if is_rel => self.target.folders.iter().position(|f| f.kind.as_deref() == Some("relations")).map(|i| vec![i]).unwrap_or_default(),
                None => return Err(ImportError::MissingParentFolder),
            };
            folder_at_mut(&mut self.target.folders, &dest).items.push(clone);
            self.classes.insert(id.clone(), kind.to_string());
            self.info(format!("{what} added: '{name}'"));
        } else if self.opts.update {
            if let Some((path, at)) = find_item(&self.target.folders, &id) {
                let t = item_common_mut(&mut folder_at_mut(&mut self.target.folders, &path).items[at]).unwrap();
                update_common(t, common);
            }
            self.info(format!("{what} synchronized: '{name}'"));
        } else {
            if !self.done.contains(&id) {
                self.info(format!("{what} not updated: '{name}'"));
            }
            self.done.insert(id);
            return Ok(());
        }
        self.done.insert(id.clone());
        if let Item::Relationship(r) = item {
            for end in [&r.source, &r.target] {
                if !self.classes.contains_key(end.as_str()) {
                    // Import the missing end right away (out of traversal order, as Archi does).
                    if let Some((p, t)) = self.imported_location(end) {
                        let (p, t) = (p.clone(), t.clone());
                        let end_item = p.items.iter().find(|i| item_common(i).is_some_and(|c| &c.id == end)).cloned();
                        if let Some(end_item) = end_item {
                            self.import_concept(&end_item, &p, &t)?;
                        }
                    }
                }
            }
            if let Some((path, at)) = find_item(&self.target.folders, &id) {
                if let Item::Relationship(t) = &mut folder_at_mut(&mut self.target.folders, &path).items[at] {
                    t.source = r.source.clone();
                    t.target = r.target.clone();
                }
            }
        }
        self.place(&id, parent, top, is_rel)?;
        self.relink_profiles.push(id);
        Ok(())
    }

    fn import_view(&mut self, d: &Diagram, item: &Item, parent: &Folder, top: &Folder) -> Result<(), ImportError> {
        let id = d.common.id.clone();
        let name = label(&d.common.name, "View");
        let exists = self.check_class(&id, "ArchimateDiagramModel")?;
        if exists && !self.opts.update {
            self.info(format!("View not updated: '{name}'"));
            return Ok(());
        }
        // Concepts shown must exist in the target.
        fn concepts(list: &[DiagramObject], out: &mut Vec<String>) {
            for o in list {
                out.extend(o.archimate_element.clone());
                out.extend(o.source_connections.iter().filter_map(|c| c.archimate_relationship.clone()));
                concepts(&o.children, out);
            }
        }
        let mut used = Vec::new();
        concepts(&d.children, &mut used);
        if let Some(missing) = used.iter().find(|c| !self.classes.contains_key(c.as_str())) {
            return Err(ImportError::MissingConcept(missing.clone()));
        }
        if !exists {
            let dest = self.target_parent(parent, top).ok_or(ImportError::MissingParentFolder)?;
            folder_at_mut(&mut self.target.folders, &dest).items.push(clone_concept(item));
            self.classes.insert(id.clone(), "ArchimateDiagramModel".into());
        }
        let (path, at) = find_item(&self.target.folders, &id).unwrap();
        if let Item::Diagram(t) = &mut folder_at_mut(&mut self.target.folders, &path).items[at] {
            if exists {
                update_common(&mut t.common, &d.common);
                t.viewpoint = d.viewpoint.clone();
            }
            // `createChildren`: the whole content is replaced (old objects are discarded).
            t.children = d.children.clone();
        }
        let mut index = HashMap::new();
        fn objects(list: &[DiagramObject], out: &mut HashMap<String, String>) {
            for o in list {
                out.insert(o.common.id.clone(), o.kind.clone());
                for c in &o.source_connections {
                    out.insert(c.common.id.clone(), c.kind.clone());
                }
                objects(&o.children, out);
            }
        }
        objects(&d.children, &mut index);
        self.classes.extend(index);
        self.info(format!("View {}: '{name}'", if exists { "synchronized" } else { "added" }));
        self.place(&id, parent, top, false)?;
        self.reconnect_view_relationships(&id);
        Ok(())
    }

    /// `DiagramModelArchimateConnection.reconnect()`: connecting sets the relationship's ends to
    /// the concepts of the connection's nodes.
    fn reconnect_view_relationships(&mut self, view: &str) {
        let Some(d) = self.target.diagrams().find(|d| d.common.id == view) else { return };
        let mut node_concept = HashMap::new();
        let mut conns = Vec::new();
        fn walk(list: &[DiagramObject], nodes: &mut HashMap<String, String>, conns: &mut Vec<(String, String, String)>) {
            for o in list {
                if let Some(e) = &o.archimate_element {
                    nodes.insert(o.common.id.clone(), e.clone());
                }
                for c in &o.source_connections {
                    if let Some(r) = &c.archimate_relationship {
                        conns.push((r.clone(), c.source.clone(), c.target.clone()));
                        nodes.insert(c.common.id.clone(), r.clone());
                    }
                }
                walk(&o.children, nodes, conns);
            }
        }
        walk(&d.children, &mut node_concept, &mut conns);
        let view_name = d.common.name.clone().unwrap_or_default();
        for (rel, s, t) in conns {
            let (Some(sc), Some(tc)) = (node_concept.get(&s).cloned(), node_concept.get(&t).cloned()) else { continue };
            let Some((path, at)) = find_item(&self.target.folders, &rel) else { continue };
            if let Item::Relationship(r) = &mut folder_at_mut(&mut self.target.folders, &path).items[at] {
                if r.source != sc || r.target != tc {
                    r.source = sc.clone();
                    r.target = tc.clone();
                    let name = label(&r.common.name, &r.kind.clone());
                    let _ = view_name;
                    self.warn(format!("Relationship '{name}' now connects '{sc}' to '{tc}'"));
                }
            }
        }
    }

    fn import_profiles(&mut self) {
        let imported: Vec<Node> = profiles(self.imported).cloned().collect();
        for p in imported {
            let key = profile_key(&p);
            let name = p.attr("name").unwrap_or("").to_string();
            let at = self.target.common.extra_children.iter().position(|n| n.name == "profile" && profile_key(n) == key);
            match at {
                None => {
                    // Appended after the last profile (profiles are the model's last children).
                    let last = self.target.common.extra_children.iter().rposition(|n| n.name == "profile");
                    let pos = last.map_or(self.target.common.extra_children.len(), |i| i + 1);
                    self.target.common.extra_children.insert(pos, p);
                    self.info(format!("Specialization added: '{name}'"));
                }
                Some(i) if self.opts.update => {
                    let t = &mut self.target.common.extra_children[i];
                    let id = t.attr("id").unwrap_or("").to_string();
                    *t = p;
                    t.set_attr("id", id);
                    self.info(format!("Specialization synchronized: '{name}'"));
                }
                Some(_) => self.info(format!("Specialization not updated: '{name}'")),
            }
        }
    }

    /// `UpdateProfilesCommand`: added/updated concepts get the target profiles matching the
    /// imported ones (type + lower-case name).
    fn relink(&mut self) {
        let imported_profiles: HashMap<String, (String, String)> =
            profiles(self.imported).map(|n| (n.attr("id").unwrap_or("").to_string(), profile_key(n))).collect();
        let target_profiles: Vec<(String, (String, String))> =
            profiles(&self.target).map(|n| (n.attr("id").unwrap_or("").to_string(), profile_key(n))).collect();
        for id in std::mem::take(&mut self.relink_profiles) {
            let Some((ip, ia)) = find_item(&self.imported.folders, &id) else { continue };
            let wanted: Vec<String> = item_common(&folder_at(&self.imported.folders, &ip).items[ia])
                .and_then(|c| c.extra_attrs.iter().find(|(k, _)| k == "profiles"))
                .map(|(_, v)| {
                    v.split_whitespace()
                        .filter_map(|p| imported_profiles.get(p))
                        .filter_map(|key| target_profiles.iter().find(|(_, k)| k == key).map(|(id, _)| id.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let Some((path, at)) = find_item(&self.target.folders, &id) else { continue };
            let c = item_common_mut(&mut folder_at_mut(&mut self.target.folders, &path).items[at]).unwrap();
            c.extra_attrs.retain(|(k, _)| k != "profiles");
            if !wanted.is_empty() {
                c.extra_attrs.push(("profiles".into(), wanted.join(" ")));
            }
        }
    }

    /// `SetArchimateReconnectionCommand`: connections whose node no longer shows the
    /// relationship's end move to the first object in the view that does, or are removed.
    fn reconnect_pass(&mut self) {
        let rels: HashMap<String, (String, String)> =
            self.target.relationships().map(|r| (r.common.id.clone(), (r.source.clone(), r.target.clone()))).collect();
        let mut removals: Vec<(String, String, String)> = Vec::new(); // (connection, name, view)
        let mut moves: Vec<(String, bool, String)> = Vec::new(); // (connection, is_source, new object)
        for d in self.target.diagrams() {
            let mut shows: Vec<(String, String)> = Vec::new(); // (object id, concept)
            let mut conns: Vec<Connection> = Vec::new();
            fn walk(list: &[DiagramObject], shows: &mut Vec<(String, String)>, conns: &mut Vec<Connection>) {
                for o in list {
                    if let Some(e) = &o.archimate_element {
                        shows.push((o.common.id.clone(), e.clone()));
                    }
                    for c in &o.source_connections {
                        if let Some(r) = &c.archimate_relationship {
                            shows.push((c.common.id.clone(), r.clone()));
                        }
                        conns.push(c.clone());
                    }
                    walk(&o.children, shows, conns);
                }
            }
            walk(&d.children, &mut shows, &mut conns);
            let concept_of = |obj: &str| shows.iter().find(|(o, _)| o == obj).map(|(_, c)| c.clone());
            let first_showing = |concept: &str| shows.iter().find(|(_, c)| c == concept).map(|(o, _)| o.clone());
            for c in conns {
                let Some((rs, rt)) = c.archimate_relationship.as_ref().and_then(|r| rels.get(r)) else { continue };
                let name = c.common.name.clone().unwrap_or_default();
                let view = d.common.name.clone().unwrap_or_default();
                for (is_source, node, want) in [(true, &c.source, rs), (false, &c.target, rt)] {
                    if concept_of(node).as_deref() != Some(want.as_str()) {
                        match first_showing(want) {
                            Some(o) => moves.push((c.common.id.clone(), is_source, o)),
                            None => removals.push((c.common.id.clone(), name.clone(), view.clone())),
                        }
                    }
                }
            }
        }
        for (conn, is_source, obj) in moves {
            let view = self.view_of(&conn);
            if is_source {
                self.warn(format!("Connection source of '{conn}' changed in View '{view}'"));
                if let Some(mut c) = self.take_connection(&conn) {
                    c.source = obj.clone();
                    self.put_connection(&obj, c);
                }
            } else {
                self.warn(format!("Connection target of '{conn}' changed in View '{view}'"));
                self.retarget(&conn, &obj);
            }
        }
        for (conn, name, view) in removals {
            if self.take_connection(&conn).is_some() {
                self.warn(format!("Connection '{name}' removed from View '{view}'"));
            }
        }
    }

    fn view_of(&self, conn: &str) -> String {
        for d in self.target.diagrams() {
            fn has(list: &[DiagramObject], id: &str) -> bool {
                list.iter().any(|o| o.source_connections.iter().any(|c| c.common.id == id) || has(&o.children, id))
            }
            if has(&d.children, conn) {
                return d.common.name.clone().unwrap_or_default();
            }
        }
        String::new()
    }

    fn objects_mut(&mut self, f: &mut dyn FnMut(&mut DiagramObject) -> bool) {
        fn walk(list: &mut [DiagramObject], f: &mut dyn FnMut(&mut DiagramObject) -> bool) -> bool {
            for o in list.iter_mut() {
                if f(o) || walk(&mut o.children, f) {
                    return true;
                }
            }
            false
        }
        fn folders(list: &mut [Folder], f: &mut dyn FnMut(&mut DiagramObject) -> bool) -> bool {
            for fo in list.iter_mut() {
                for item in fo.items.iter_mut() {
                    if let Item::Diagram(d) = item {
                        if walk(&mut d.children, f) {
                            return true;
                        }
                    }
                }
                if folders(&mut fo.folders, f) {
                    return true;
                }
            }
            false
        }
        folders(&mut self.target.folders, f);
    }

    fn take_connection(&mut self, id: &str) -> Option<Connection> {
        let mut taken = None;
        self.objects_mut(&mut |o| match o.source_connections.iter().position(|c| c.common.id == id) {
            Some(at) => {
                taken = Some(o.source_connections.remove(at));
                true
            }
            None => false,
        });
        let c = taken?;
        let target = c.target.clone();
        self.objects_mut(&mut |o| {
            if o.common.id == target {
                o.target_connections.retain(|t| t != id);
                return true;
            }
            false
        });
        Some(c)
    }

    fn put_connection(&mut self, owner: &str, c: Connection) {
        let (id, target) = (c.common.id.clone(), c.target.clone());
        let mut slot = Some(c);
        self.objects_mut(&mut |o| {
            if o.common.id == owner {
                o.source_connections.push(slot.take().unwrap());
                return true;
            }
            false
        });
        self.objects_mut(&mut |o| {
            if o.common.id == target {
                o.target_connections.push(id.clone());
                return true;
            }
            false
        });
    }

    fn retarget(&mut self, conn: &str, obj: &str) {
        let mut old = None;
        self.objects_mut(&mut |o| {
            if let Some(c) = o.source_connections.iter_mut().find(|c| c.common.id == conn) {
                old = Some(std::mem::replace(&mut c.target, obj.to_string()));
                return true;
            }
            false
        });
        let Some(old) = old else { return };
        let conn = conn.to_string();
        self.objects_mut(&mut |o| {
            if o.common.id == old {
                o.target_connections.retain(|t| *t != conn);
            }
            if o.common.id == obj {
                o.target_connections.push(conn.clone());
            }
            false
        });
    }
}
