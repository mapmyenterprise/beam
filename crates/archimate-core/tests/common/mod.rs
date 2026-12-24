//! Shared by the randomised tests (index, diff): fixtures, a seeded random generator, the ids in a
//! model by kind, and one random editor command.
#![allow(dead_code)]

use archimate_core::edit::{Command, EditError, Editor, FindQuery, NewImage, Order, Specialization};
use archimate_core::index::Kind;
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, DiagramObject, Item, Model};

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
