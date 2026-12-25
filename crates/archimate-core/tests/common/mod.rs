//! Shared by the randomised tests (index, diff): fixtures, a seeded random generator, the ids in a
//! model by kind, and one random editor command.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use archimate_core::edit::{Command, EditError, Editor, FindQuery, NewImage, Order, Specialization};
use archimate_core::index::Kind;
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, DiagramObject, Folder, Item, Model};

pub const FIXTURES: [&str; 3] = [
    include_str!("../../../../tests/fixtures/basic.archimate"),
    include_str!("../../../../tests/fixtures/conn-to-conn.archimate"),
    include_str!("../../../../tests/fixtures/junctions.archimate"),
];

/// Deterministic random numbers (xorshift64), so a failing run can be replayed from its seed.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn pick(&mut self, v: &[String]) -> String {
        if v.is_empty() {
            "missing".into()
        } else {
            v[self.below(v.len())].clone()
        }
    }
}

/// Ids in the model by what they are, from a walk over the model (not the index).
#[derive(Default)]
pub struct Pools {
    pub folders: Vec<String>,
    pub user_folders: Vec<String>,
    pub elements: Vec<String>,
    pub relationships: Vec<String>,
    pub views: Vec<String>,
    pub objects: Vec<String>,
    pub connections: Vec<String>,
    /// Every id with its kind and the id of its view (objects, connections).
    pub all: Vec<(String, Kind, Option<String>)>,
}

pub fn pools(m: &Model) -> Pools {
    fn objects(view: &str, list: &[DiagramObject], p: &mut Pools) {
        for o in list {
            p.objects.push(o.common.id.clone());
            p.all.push((o.common.id.clone(), Kind::Object, Some(view.to_string())));
            for c in &o.source_connections {
                p.connections.push(c.common.id.clone());
                p.all.push((c.common.id.clone(), Kind::Connection, Some(view.to_string())));
            }
            objects(view, &o.children, p);
        }
    }
    let mut p = Pools::default();
    p.all.push((m.common.id.clone(), Kind::Model, None));
    for f in m.all_folders() {
        p.folders.push(f.common.id.clone());
        if f.kind.is_none() {
            p.user_folders.push(f.common.id.clone());
        }
        p.all.push((f.common.id.clone(), Kind::Folder, None));
        for item in &f.items {
            match item {
                Item::Element(e) => {
                    p.elements.push(e.common.id.clone());
                    p.all.push((e.common.id.clone(), Kind::Element, None));
                }
                Item::Relationship(r) => {
                    p.relationships.push(r.common.id.clone());
                    p.all.push((r.common.id.clone(), Kind::Relationship, None));
                }
                Item::Diagram(d) => {
                    p.views.push(d.common.id.clone());
                    p.all.push((d.common.id.clone(), Kind::Diagram, None));
                    objects(&d.common.id, &d.children, &mut p);
                }
                Item::Other(_) => {}
            }
        }
    }
    p
}

pub const ELEMENT_TYPES: [&str; 6] = ["BusinessActor", "BusinessRole", "ApplicationComponent", "Node", "Junction", "Grouping"];

/// One random command; errors are part of the test (a refused command must leave the index alone).
pub fn step(ed: &mut Editor, rng: &mut Rng) -> String {
    let p = pools(ed.model());
    let containers: Vec<String> = p.views.iter().chain(&p.objects).cloned().collect();
    let concepts: Vec<String> = p.elements.iter().chain(&p.relationships).cloned().collect();
    let kind = ELEMENT_TYPES[rng.below(ELEMENT_TYPES.len())];
    let (x, y) = (rng.below(600) as i32, rng.below(400) as i32);
    let source_end = rng.below(2) == 0;
    let n = rng.below(30);
    let name = match n {
        0 => format!("create_concept {:?}", ed.create_concept(kind, "c", Some(&rng.pick(&p.folders))).err()),
        1 => format!("create_relationship {:?}", ed.create_relationship("AssociationRelationship", "", &rng.pick(&concepts), &rng.pick(&concepts), None).err()),
        2 => format!("create_view {:?}", ed.create_view("v", None).err()),
        3 => format!("create_folder {:?}", ed.create_folder(&rng.pick(&p.folders), "f").err()),
        4 => format!(
            "move_to_folder {:?}",
            ed.move_to_folder(&rng.pick(&p.folders.iter().chain(&concepts).chain(&p.views).cloned().collect::<Vec<_>>()), &rng.pick(&p.folders)).err()
        ),
        5 => format!("create_element {:?}", ed.create_element(&rng.pick(&containers), kind, "e", x, y, None, None).err()),
        6 => format!("add_to_view {:?}", ed.add_to_view(&rng.pick(&containers), &rng.pick(&p.elements), x, y, None).err()),
        7 => format!(
            "add_element_to_view {:?}",
            ed.add_element_to_view(&rng.pick(&containers), &rng.pick(&p.elements), Bounds { x, y, width: -1, height: -1 }).err()
        ),
        8 => {
            let (v, a, b) = (rng.pick(&p.views), rng.pick(&p.objects), rng.pick(&p.objects));
            format!("create_connection {:?}", ed.create_connection(&v, &a, &b, "AssociationRelationship").err())
        }
        9 => {
            // A relationship whose two ends are shown on one view (random objects rarely match).
            let m = ed.model();
            let shown: Vec<(String, String, String)> = m
                .diagrams()
                .flat_map(|d| {
                    let mut figures: Vec<&DiagramObject> = Vec::new();
                    fn walk<'a>(list: &'a [DiagramObject], out: &mut Vec<&'a DiagramObject>) {
                        for o in list {
                            out.push(o);
                            walk(&o.children, out);
                        }
                    }
                    walk(&d.children, &mut figures);
                    let on_view = |e: &str| figures.iter().find(|o| o.archimate_element.as_deref() == Some(e)).map(|o| o.common.id.clone());
                    m.relationships().filter_map(|r| Some((r.common.id.clone(), on_view(&r.source)?, on_view(&r.target)?))).collect::<Vec<_>>()
                })
                .collect();
            let (r, a, b) = if shown.is_empty() { Default::default() } else { shown[rng.below(shown.len())].clone() };
            format!("add_relationship_to_view {:?}", ed.add_relationship_to_view(&r, &a, &b).err())
        }
        10 => format!("create_note {:?}", ed.create_note(&rng.pick(&containers), x, y, -1, -1, "n").err()),
        11 => format!("create_group {:?}", ed.create_group(&rng.pick(&containers), x, y, -1, -1).err()),
        12 => {
            let ends: Vec<String> = p.objects.iter().chain(&p.connections).cloned().collect();
            format!("create_plain_connection {:?}", ed.create_plain_connection(&rng.pick(&ends), &rng.pick(&ends)).err())
        }
        13 => format!("nest {:?}", ed.nest(&rng.pick(&containers), &[(rng.pick(&p.objects), x, y)], &[]).err()),
        14 => format!("set_bounds {:?}", ed.set_bounds(&[(rng.pick(&p.objects), Bounds { x, y, width: 120, height: 55 })]).err()),
        15 => format!("rename {:?}", ed.rename(&rng.pick(&p.all.iter().map(|a| a.0.clone()).collect::<Vec<_>>()), "r").err()),
        16 => {
            let ends: Vec<String> = p.objects.iter().chain(&p.connections).cloned().collect();
            format!("reconnect {:?}", ed.reconnect(&rng.pick(&p.connections), &rng.pick(&ends), source_end).err())
        }
        17 => format!("set_relationship_end {:?}", ed.set_relationship_end(&rng.pick(&p.relationships), &rng.pick(&concepts), source_end).err()),
        18 => format!("delete_from_view {:?}", ed.delete_from_view(&rng.pick(&p.views), &[rng.pick(&p.objects), rng.pick(&p.connections)]).err()),
        19 => format!("delete_from_model {:?}", ed.delete_from_model(&[rng.pick(&concepts)]).err()),
        20 => format!("delete_view {:?}", ed.delete_view(&rng.pick(&p.views)).err()),
        21 => format!("delete_folder {:?}", ed.delete_folder(&rng.pick(&p.user_folders)).err()),
        22 => format!(
            "delete_diagram_component {:?}",
            ed.delete_diagram_component(&rng.pick(&p.objects.iter().chain(&p.connections).cloned().collect::<Vec<_>>())).err()
        ),
        23 => {
            let pasted = ed.copy(&[rng.pick(&p.objects), rng.pick(&p.objects)]).and_then(|clip| ed.paste(&rng.pick(&p.views), &clip, 20, 20));
            format!("copy/paste {:?}", pasted.err())
        }
        24 => {
            let order = [Order::BringToFront, Order::BringForward, Order::SendBackward, Order::SendToBack][rng.below(4)];
            format!("reorder {:?}", ed.reorder(&[rng.pick(&p.objects)], order).err())
        }
        25 => format!("bendpoint {:?}", ed.create_bendpoint(&rng.pick(&p.connections), 0, x, y).err()),
        26 if rng.below(2) == 0 => {
            // A script run: several edits on a copy, while the model may change, too.
            let base = to_archimate_xml(ed.model());
            let mut copy = Editor::new(from_archimate_xml(&base).unwrap(), rng.next());
            for _ in 0..1 + rng.below(8) {
                step(&mut copy, rng);
            }
            for _ in 0..rng.below(4) {
                step(ed, rng);
            }
            let (id, patch) = (copy.model().common.id.clone(), copy.changes().unwrap_or_default());
            let done = ed.apply_changes("Script", &id, patch);
            assert!(!matches!(done, Err(EditError::InvalidPatch { .. })), "what a script does is never refused as invalid: {done:?}");
            format!("apply_changes {done:?}")
        }
        26 => {
            // A whole-model replacement: the index is rebuilt.
            let xml = to_archimate_xml(ed.model()).replacen("name=\"", "name=\"x", 1);
            ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
            "replace_with".into()
        }
        27 => format!("undo {:?}", ed.undo()),
        28 => format!("redo {:?}", ed.redo()),
        _ => match rng.below(24) {
            0..=4 => {
                let one = if source_end { rng.pick(&p.relationships) } else { rng.pick(&p.elements) };
                let kind = if source_end { "AssociationRelationship" } else { kind };
                format!("change_type {:?}", ed.change_type(&[one], kind, None, false).err())
            }
            5 => format!("delete_model_objects {:?}", ed.delete_model_objects(&[rng.pick(&concepts), rng.pick(&p.user_folders)]).err()),
            6 => format!("move_items_to_folder {:?}", ed.move_items_to_folder(&[rng.pick(&concepts), rng.pick(&concepts)], &rng.pick(&p.folders)).err()),
            7 => format!("create_legend {:?}", ed.create_legend(&rng.pick(&p.views), x, y, -1, -1).err()),
            8 => {
                let some = [rng.pick(&p.relationships), rng.pick(&p.relationships)];
                format!("set_attributes {:?}", ed.set_attributes(&some, "directed", source_end.then_some("true")).err())
            }
            9 | 10 => {
                let items = [rng.pick(&p.elements), rng.pick(&p.relationships), rng.pick(&p.views)];
                format!("drop_on_view {:?}", ed.drop_on_view(&rng.pick(&containers), &items, x, y, source_end).err())
            }
            11 => {
                let pasted = ed.copy(&[rng.pick(&p.objects), rng.pick(&p.objects)]).and_then(|clip| ed.paste_special(&rng.pick(&p.views), &clip, 20, 20));
                format!("paste_special {:?}", pasted.err())
            }
            12 => match ed.copy_format(&rng.pick(&p.objects)) {
                Some(format) => format!("paste_format {:?}", ed.paste_format(&format, &rng.pick(&p.objects)).err()),
                None => "copy_format".into(),
            },
            13 => format!("set_connection_router {:?}", ed.set_connection_router(&rng.pick(&p.views), source_end).err()),
            14 => format!("duplicate {:?}", ed.execute(Command::Duplicate { ids: vec![rng.pick(&p.elements), rng.pick(&p.views)] }).err()),
            15 => {
                let query = FindQuery { text: "r".into(), ..Default::default() };
                format!("replace {:?}", ed.execute(Command::Replace { query, replacement: "R".into(), ids: None }).err())
            }
            16 | 17 => {
                // One more specialization, or the first one gone.
                let now = ed.specializations();
                let known = Some(now.iter().map(|s| s.id.clone()).collect());
                let keep = now.iter().skip(usize::from(source_end));
                let mut specializations: Vec<Specialization> = keep
                    .map(|s| Specialization { id: Some(s.id.clone()), name: s.name.clone(), concept_type: s.concept_type.clone(), image_path: None })
                    .collect();
                specializations.push(Specialization { id: None, name: format!("s{x}"), concept_type: kind.into(), image_path: None });
                format!("change_specializations {:?}", ed.execute(Command::ChangeSpecializations { specializations, images: vec![], known }).err())
            }
            18 | 19 => {
                let all: Vec<String> = ed.specializations().into_iter().map(|s| s.id).collect();
                let specialization = Some(rng.pick(&all)).filter(|s| !s.is_empty());
                format!("set_specialization {:?}", ed.execute(Command::SetSpecialization { ids: p.elements.clone(), specialization }).err())
            }
            20 => {
                let image = NewImage { path: format!("images/{x}.png"), bytes: vec![x as u8] };
                let command = Command::SetFigureImage { ids: vec![rng.pick(&p.objects)], path: Some(image.path.clone()), image: Some(image) };
                format!("set_figure_image {:?}", ed.execute(command).err())
            }
            undos => {
                for _ in 20..undos {
                    ed.undo();
                }
                "undo several".into()
            }
        },
    };
    name
}

pub fn objects<'m>(list: &'m [DiagramObject], out: &mut Vec<&'m DiagramObject>) {
    for o in list {
        out.push(o);
        objects(&o.children, out);
    }
}

/// What is wrong in a model: ids used twice, references to nothing, relationships Archi refuses.
pub fn faults(m: &Model) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut kinds: HashMap<&str, &str> = HashMap::from([(m.common.id.as_str(), "model")]);
    let add = |id: &str, out: &mut HashSet<String>, fresh: bool| {
        if !fresh || id.is_empty() {
            out.insert(format!("id {id} twice"));
        }
    };
    for f in m.all_folders() {
        add(&f.common.id, &mut out, kinds.insert(&f.common.id, "folder").is_none());
        for i in &f.items {
            let kind = match i {
                Item::Element(_) => "element",
                Item::Relationship(_) => "relationship",
                Item::Diagram(_) => "view",
                Item::Other(_) => "other",
            };
            let id = i.id().unwrap_or_default();
            add(id, &mut out, kinds.insert(id, kind).is_none());
        }
    }
    let profiles: HashSet<&str> = m.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| n.attr("id")).collect();
    if profiles.len() < m.common.extra_children.iter().filter(|n| n.name == "profile").count() {
        out.insert("two specializations with one id".into());
    }
    let commons = m.elements().map(|e| &e.common).chain(m.relationships().map(|r| &r.common));
    for c in commons {
        let links = c.extra_attrs.iter().filter(|(k, _)| k == "profiles").flat_map(|(_, v)| v.split_whitespace());
        out.extend(links.filter(|p| !profiles.contains(p)).map(|p| format!("{} has no specialization {p}", c.id)));
    }
    for r in m.relationships() {
        for end in [&r.source, &r.target] {
            if !matches!(kinds.get(end.as_str()), Some(&("element" | "relationship"))) {
                out.insert(format!("{} ends at {end}", r.common.id));
            }
        }
    }
    out.extend(archimate_core::rules::validate(m).into_iter().map(|i| format!("{} is not allowed", i.relationship_id)));
    let ends: HashMap<&str, (&str, &str)> = m.relationships().map(|r| (r.common.id.as_str(), (r.source.as_str(), r.target.as_str()))).collect();
    for d in m.diagrams() {
        let mut figures = Vec::new();
        objects(&d.children, &mut figures);
        let mut shows: HashMap<&str, &str> = HashMap::new();
        for o in &figures {
            add(&o.common.id, &mut out, kinds.insert(&o.common.id, "drawn").is_none());
            shows.insert(&o.common.id, o.archimate_element.as_deref().unwrap_or_default());
            for c in &o.source_connections {
                add(&c.common.id, &mut out, kinds.insert(&c.common.id, "drawn").is_none());
                shows.insert(&c.common.id, c.archimate_relationship.as_deref().unwrap_or_default());
            }
        }
        for o in &figures {
            if o.archimate_element.as_ref().is_some_and(|e| kinds.get(e.as_str()) != Some(&"element")) {
                out.insert(format!("{} shows {:?}", o.common.id, o.archimate_element));
            }
            let view = o.common.extra_attrs.iter().find(|(k, _)| k == "model" && o.kind == "DiagramModelReference");
            if view.is_some_and(|(_, v)| kinds.get(v.as_str()) != Some(&"view")) {
                out.insert(format!("{} refers to {view:?}", o.common.id));
            }
            for c in &o.source_connections {
                if !shows.contains_key(c.source.as_str()) || !shows.contains_key(c.target.as_str()) {
                    out.insert(format!("connection {} from {} to {}", c.common.id, c.source, c.target));
                }
                if let Some(r) = &c.archimate_relationship {
                    let shown = (shows.get(c.source.as_str()).copied().unwrap_or_default(), shows.get(c.target.as_str()).copied().unwrap_or_default());
                    if ends.get(r.as_str()) != Some(&shown) {
                        out.insert(format!("connection {} shows {r} between others", c.common.id));
                    }
                }
            }
        }
    }
    out
}

/// Break a file in ways nobody's program would.
pub fn mangle(m: &mut Model, foreign: &Model, rng: &mut Rng) {
    let mut ids: Vec<String> = pools(m).all.into_iter().chain(pools(foreign).all).map(|(id, ..)| id).collect();
    ids.extend(["".into(), "nowhere".into()]);
    let kinds = ["BusinessActor", "Junction", "Grouping", "Nonsense", "Node"];
    fn folders(list: &mut [Folder], f: &mut dyn FnMut(&mut Folder)) {
        for x in list {
            f(x);
            folders(&mut x.folders, f);
        }
    }
    fn figures(list: &mut [DiagramObject], f: &mut dyn FnMut(&mut DiagramObject)) {
        for x in list {
            f(x);
            figures(&mut x.children, f);
        }
    }
    let mut hit = |n: usize| (rng.below(12) == 0).then(|| rng.below(n));
    folders(&mut m.folders, &mut |f| {
        if let Some(i) = hit(ids.len()) {
            f.common.id = ids[i].clone();
        }
        if hit(1).is_some() {
            f.kind = [None, Some("business".into()), Some("nonsense".into())][hit(3).unwrap_or(0)].clone();
        }
        for item in &mut f.items {
            match item {
                Item::Element(e) => {
                    hit(ids.len()).into_iter().for_each(|i| e.common.id = ids[i].clone());
                    hit(kinds.len()).into_iter().for_each(|i| e.kind = kinds[i].into());
                }
                Item::Relationship(r) => {
                    hit(ids.len()).into_iter().for_each(|i| r.common.id = ids[i].clone());
                    hit(ids.len()).into_iter().for_each(|i| r.source = ids[i].clone());
                    hit(ids.len()).into_iter().for_each(|i| r.target = ids[i].clone());
                    hit(2).into_iter().for_each(|i| r.kind = ["CompositionRelationship", "NonsenseRelationship"][i].into());
                }
                Item::Diagram(d) => {
                    hit(ids.len()).into_iter().for_each(|i| d.common.id = ids[i].clone());
                    figures(&mut d.children, &mut |o| {
                        hit(ids.len()).into_iter().for_each(|i| o.common.id = ids[i].clone());
                        hit(ids.len()).into_iter().for_each(|i| o.archimate_element = Some(ids[i].clone()));
                        for c in &mut o.source_connections {
                            hit(ids.len()).into_iter().for_each(|i| c.common.id = ids[i].clone());
                            hit(ids.len()).into_iter().for_each(|i| c.source = ids[i].clone());
                            hit(ids.len()).into_iter().for_each(|i| c.target = ids[i].clone());
                            hit(ids.len()).into_iter().for_each(|i| c.archimate_relationship = Some(ids[i].clone()));
                        }
                    });
                }
                Item::Other(_) => {}
            }
        }
        if let Some(i) = hit(f.items.len().max(1)).filter(|i| *i < f.items.len()) {
            let again = f.items[i].clone();
            f.items.push(again);
        }
    });
}

/// Set one to four ids to another object's, to nothing, or take them out; or put an entry in twice.
pub fn damage(xml: &str, rng: &mut Rng) -> String {
    let mut xml = xml.to_string();
    for _ in 0..1 + rng.below(4) {
        let places: Vec<(usize, usize)> = xml.match_indices(" id=\"").map(|(at, _)| (at, at + 5 + xml[at + 5..].find('"').unwrap() + 1)).collect();
        let (from, to) = places[rng.below(places.len())];
        let (a, b) = places[rng.below(places.len())];
        let new = match rng.below(4) {
            0 => String::new(),
            1 => " id=\"\"".to_string(),
            _ => xml[a..b].to_string(),
        };
        xml.replace_range(from..to, &new);
    }
    if rng.below(4) == 0 {
        // A whole folder there twice.
        let folders: Vec<usize> = xml.match_indices("\n  <folder").map(|(at, _)| at).collect();
        let at = folders[rng.below(folders.len())];
        let end = at + xml[at..].find("\n  </folder>").map_or(0, |e| e + "\n  </folder>".len());
        let again = xml[at..end].to_string();
        xml.insert_str(at, &again);
    }
    xml
}
