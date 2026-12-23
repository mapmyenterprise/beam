//! Copy and paste of diagram objects, after Archi's `CopySnapshot`
//! (sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/diagram/actions/CopySnapshot.java):
//!
//! - Copy takes a snapshot of the selected objects that have no selected ancestor (containers
//!   bring their children), plus every connection whose two ends are both copied ("automatic
//!   connections"; `COPY_SELECTED_CONNECTIONS = false`), plus the concepts they show. The snapshot
//!   survives cut, deletion and switching to another model.
//! - Paste puts new diagram objects on the target view. It references the same concepts, unless
//!   the target view already shows one of them, a concept was deleted, or the target is another
//!   model (`needsNewArchimateConcepts`): then new concepts are created, elements named
//!   "<name> (copy)" within the same model.
//!
//! Not checked against real Archi: pasting can't be driven headless (no jArchi API).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::*;

/// A copied snapshot (plain data, kept by the UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Clip {
    /// Id of the model it was copied from.
    pub model: String,
    /// Top-level objects with their children; top-level bounds are absolute. No connections.
    pub objects: Vec<DiagramObject>,
    /// Connections between copied objects (ends are the copied objects' ids).
    pub connections: Vec<Connection>,
    /// Copies of the elements and relationships shown.
    pub concepts: Vec<Item>,
    /// Profiles (specializations) of those concepts, for pasting into another model.
    pub profiles: Vec<crate::xml::Node>,
}

impl Clip {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }
}

fn subtree_ids(o: &DiagramObject, out: &mut HashSet<String>) {
    out.insert(o.common.id.clone());
    for c in &o.children {
        subtree_ids(c, out);
    }
}

fn strip_connections(o: &mut DiagramObject) {
    o.source_connections.clear();
    o.target_connections.clear();
    for c in &mut o.children {
        strip_connections(c);
    }
}

impl Editor {
    /// Snapshot of the selected diagram objects (`ids`, all on one view; connections in `ids` are
    /// ignored, connections between copied objects come along automatically).
    pub fn copy(&self, ids: &[String]) -> Result<Clip, EditError> {
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let at = self.indexed();
        let first = ids.iter().find_map(|id| at.object(id)).ok_or(EditError::Empty)?;
        let d = first.0;

        // Top-level selected objects in document (z-) order, each with its absolute position.
        let mut objects = Vec::new();
        fn walk(list: &[DiagramObject], ox: i32, oy: i32, selected: &HashSet<&str>, out: &mut Vec<DiagramObject>) {
            for o in list {
                let b = o.bounds.unwrap_or_default();
                if selected.contains(o.common.id.as_str()) {
                    let mut copy = o.clone();
                    copy.bounds = Some(Bounds { x: ox + b.x, y: oy + b.y, ..b });
                    out.push(copy);
                } else {
                    walk(&o.children, ox + b.x, oy + b.y, selected, out);
                }
            }
        }
        walk(&d.children, 0, 0, &selected, &mut objects);
        if objects.is_empty() {
            return Err(EditError::Empty);
        }

        let mut mapped = HashSet::new();
        for o in &objects {
            subtree_ids(o, &mut mapped);
        }
        // Automatic connections: both ends copied.
        let mut connections = Vec::new();
        walk_objects(&d.children, &mut |o| {
            for c in &o.source_connections {
                if mapped.contains(&c.source) && mapped.contains(&c.target) {
                    connections.push(c.clone());
                }
            }
        });
        for o in &mut objects {
            strip_connections(o);
        }

        // The concepts shown, and their profiles.
        let mut wanted: Vec<String> = Vec::new();
        for o in &objects {
            walk_objects(std::slice::from_ref(o), &mut |x| wanted.extend(x.archimate_element.clone()));
        }
        wanted.extend(connections.iter().filter_map(|c| c.archimate_relationship.clone()));
        let concepts: Vec<Item> = wanted.iter().filter_map(|id| at.item(id).cloned()).collect();
        let profile_ids: HashSet<String> = concepts
            .iter()
            .filter_map(|i| match i {
                Item::Element(e) => Some(&e.common),
                Item::Relationship(r) => Some(&r.common),
                _ => None,
            })
            .flat_map(|c| c.extra_attrs.iter().filter(|(k, _)| k == "profiles").flat_map(|(_, v)| v.split_whitespace().map(str::to_string)))
            .collect();
        let profiles = self
            .model
            .common
            .extra_children
            .iter()
            .filter(|n| n.name == "profile" && n.attr("id").is_some_and(|id| profile_ids.contains(id)))
            .cloned()
            .collect();

        Ok(Clip { model: self.model.common.id.clone(), objects, connections, concepts, profiles })
    }

    /// Paste `clip` onto view `view`, moved by (`dx`, `dy`). One undo step "Paste". Returns the
    /// ids of the new top-level objects.
    pub(crate) fn cmd_paste(&mut self, view: &str, clip: &Clip, dx: i32, dy: i32) -> Result<Vec<String>, EditError> {
        self.paste_clip(view, clip, dx, dy, false)
    }

    /// Archi's Paste Special (`PasteSpecialAction`, preference `DIAGRAM_PASTE_SPECIAL_BEHAVIOR` 0,
    /// the default): within the same model the figures always show the copied concepts again ("by
    /// reference"), also on a view that shows them already; from another model it pastes copies.
    /// Beam also copies a concept that was deleted meanwhile (Archi would refer to it).
    pub(crate) fn cmd_paste_special(&mut self, view: &str, clip: &Clip, dx: i32, dy: i32) -> Result<Vec<String>, EditError> {
        self.paste_clip(view, clip, dx, dy, true)
    }

    fn paste_clip(&mut self, view: &str, clip: &Clip, dx: i32, dy: i32, special: bool) -> Result<Vec<String>, EditError> {
        let target = self.diagram(view)?.clone();
        if clip.is_empty() {
            return Err(EditError::Empty);
        }
        let same_model = clip.model == self.model.common.id;
        let concept_ids: HashSet<String> = clip.concepts.iter().filter_map(|i| i.id().map(str::to_string)).collect();

        // `needsNewArchimateConcepts`: another model, a deleted concept, or one already on the view.
        let exists = |id: &str| self.indexed().is_concept(id);
        let mut on_view = false;
        walk_objects(&target.children, &mut |o| {
            on_view |= o.archimate_element.as_ref().is_some_and(|e| concept_ids.contains(e))
                || o.source_connections.iter().any(|c| c.archimate_relationship.as_ref().is_some_and(|r| concept_ids.contains(r)));
        });
        let new_concepts = !same_model || (on_view && !special) || concept_ids.iter().any(|id| !exists(id));

        let mut ops = Vec::new();
        let mut concept_map: HashMap<String, String> = HashMap::new();
        let mut object_map: HashMap<String, String> = HashMap::new();
        fn map_objects(o: &DiagramObject, ids: &mut IdGen, map: &mut HashMap<String, String>) {
            map.insert(o.common.id.clone(), ids.next_id());
            for c in &o.children {
                map_objects(c, ids, map);
            }
        }
        for o in &clip.objects {
            map_objects(o, &mut self.ids, &mut object_map);
        }

        if new_concepts {
            // Profiles: reuse the target's by name + type, else copy (another model only).
            let mut profile_map: HashMap<String, String> = HashMap::new();
            if !same_model {
                for p in &clip.profiles {
                    let key = (p.attr("conceptType"), p.attr("name").map(str::to_lowercase));
                    let existing = self
                        .model
                        .common
                        .extra_children
                        .iter()
                        .find(|n| n.name == "profile" && (n.attr("conceptType"), n.attr("name").map(str::to_lowercase)) == key);
                    let id = match existing {
                        Some(n) => n.attr("id").unwrap_or("").to_string(),
                        None => {
                            // A copy goes into the target model (part of the same undo step).
                            let mut copy = p.clone();
                            let id = self.ids.next_id();
                            copy.set_attr("id", id.clone());
                            ops.push(Op::InsertProfile { index: None, profile: Box::new(copy) });
                            id
                        }
                    };
                    profile_map.insert(p.attr("id").unwrap_or("").to_string(), id);
                }
            }
            let relink = |c: &mut Common| {
                if same_model {
                    return;
                }
                for (k, v) in c.extra_attrs.iter_mut() {
                    if k == "profiles" {
                        *v = v.split_whitespace().filter_map(|p| profile_map.get(p).cloned()).collect::<Vec<_>>().join(" ");
                    }
                }
                c.extra_attrs.retain(|(k, v)| k != "profiles" || !v.is_empty());
            };
            // Elements in pre-order of the pasted objects, then relationships; each into its default folder.
            let mut order: Vec<String> = Vec::new();
            for o in &clip.objects {
                walk_objects(std::slice::from_ref(o), &mut |x| order.extend(x.archimate_element.clone()));
            }
            for id in order {
                if concept_map.contains_key(&id) {
                    continue;
                }
                let Some(Item::Element(e)) = clip.concepts.iter().find(|i| i.id() == Some(id.as_str())) else { continue };
                let mut e = e.clone();
                let new_id = self.ids.next_id();
                concept_map.insert(id.clone(), new_id.clone());
                e.common.id = new_id;
                if same_model {
                    e.common.name = Some(format!("{} (copy)", e.common.name.clone().unwrap_or_default()));
                }
                relink(&mut e.common);
                let folder = top_folder(&self.model, catalog::element_type(&e.kind).map_or("other", |t| t.folder))?;
                ops.push(Op::InsertItem { folder, index: None, item: Item::Element(e) });
            }
            // Relationship copies are connected to the pasted objects' concepts.
            let concept_of_object: HashMap<String, String> = {
                let mut m = HashMap::new();
                for o in &clip.objects {
                    walk_objects(std::slice::from_ref(o), &mut |x| {
                        if let Some(e) = &x.archimate_element {
                            m.insert(x.common.id.clone(), e.clone());
                        }
                    });
                }
                m
            };
            for c in &clip.connections {
                let Some(rid) = &c.archimate_relationship else { continue };
                if concept_map.contains_key(rid) {
                    continue;
                }
                let Some(Item::Relationship(r)) = clip.concepts.iter().find(|i| i.id() == Some(rid.as_str())) else { continue };
                let (Some(s), Some(t)) = (concept_of_object.get(&c.source), concept_of_object.get(&c.target)) else { continue };
                let mut r = r.clone();
                let new_id = self.ids.next_id();
                concept_map.insert(rid.clone(), new_id.clone());
                r.common.id = new_id;
                r.source = concept_map[s].clone();
                r.target = concept_map[t].clone();
                relink(&mut r.common);
                ops.push(Op::InsertItem { folder: top_folder(&self.model, FOLDER_RELATIONS)?, index: None, item: Item::Relationship(r) });
            }
        } else {
            for id in &concept_ids {
                concept_map.insert(id.clone(), id.clone());
            }
        }

        // New objects with new ids; connections go into their (new) source object.
        fn rebuild(o: &DiagramObject, objects: &HashMap<String, String>, concepts: &HashMap<String, String>) -> DiagramObject {
            let mut n = o.clone();
            n.common.id = objects[&o.common.id].clone();
            n.archimate_element = o.archimate_element.as_ref().map(|e| concepts.get(e).cloned().unwrap_or_else(|| e.clone()));
            n.children = o.children.iter().map(|c| rebuild(c, objects, concepts)).collect();
            n
        }
        let mut pasted: Vec<DiagramObject> = clip.objects.iter().map(|o| rebuild(o, &object_map, &concept_map)).collect();
        for o in &mut pasted {
            let b = o.bounds.unwrap_or_default();
            o.bounds = Some(Bounds { x: b.x + dx, y: b.y + dy, ..b });
        }
        for c in &clip.connections {
            let mut n = c.clone();
            n.common.id = self.ids.next_id();
            n.source = object_map[&c.source].clone();
            n.target = object_map[&c.target].clone();
            n.archimate_relationship = c.archimate_relationship.as_ref().map(|r| concept_map.get(r).cloned().unwrap_or_else(|| r.clone()));
            n.target_connections.clear();
            let (owner, target, id) = (n.source.clone(), n.target.clone(), n.common.id.clone());
            for o in &mut pasted {
                if let Some(x) = find_object_mut(std::slice::from_mut(o), &owner) {
                    x.source_connections.push(n);
                    break;
                }
            }
            for o in &mut pasted {
                if let Some(x) = find_object_mut(std::slice::from_mut(o), &target) {
                    x.target_connections.push(id);
                    break;
                }
            }
        }
        let top: Vec<String> = pasted.iter().map(|o| o.common.id.clone()).collect();
        ops.extend(pasted.into_iter().map(|object| Op::InsertObject { parent: view.to_string(), index: None, object: Box::new(object) }));
        self.commit("Paste", ops)?;
        Ok(top)
    }
}
