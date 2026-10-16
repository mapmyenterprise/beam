//! The editor's id index (backlog 45, `src/index.rs`): through any sequence of commands, undo and
//! redo it stays equal to an index built from scratch, and lookups through it (with positions that
//! have gone stale) find the same objects as a walk over the model.

use archimate_core::edit::{Editor, Order};
use archimate_core::index::{Indexed, Kind, ModelIndex};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, DiagramObject, Item, Model};

const FIXTURES: [&str; 3] = [
    include_str!("../../../tests/fixtures/basic.archimate"),
    include_str!("../../../tests/fixtures/conn-to-conn.archimate"),
    include_str!("../../../tests/fixtures/junctions.archimate"),
];

/// Deterministic random numbers (xorshift64), so a failing run can be replayed from its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick(&mut self, v: &[String]) -> String {
        if v.is_empty() {
            "missing".into()
        } else {
            v[self.below(v.len())].clone()
        }
    }
}

/// Ids in the model by what they are, from a walk over the model (not the index).
#[derive(Default)]
struct Pools {
    folders: Vec<String>,
    user_folders: Vec<String>,
    elements: Vec<String>,
    relationships: Vec<String>,
    views: Vec<String>,
    objects: Vec<String>,
    connections: Vec<String>,
    /// Every id with its kind and the id of its view (objects, connections).
    all: Vec<(String, Kind, Option<String>)>,
}

fn pools(m: &Model) -> Pools {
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

/// Lookups through the editor's index agree with the walk.
fn check_lookups(ed: &Editor, context: &str) {
    let at: Indexed = ed.indexed();
    for (id, kind, view) in pools(ed.model()).all {
        assert_eq!(at.kind(&id), Some(kind), "{context}: kind of {id}");
        assert_eq!(at.common(&id).map(|c| c.id.as_str()), Some(id.as_str()), "{context}: common of {id}");
        match kind {
            Kind::Object => assert_eq!(at.object(&id).map(|(d, o)| (d.common.id.clone(), o.common.id.clone())), Some((view.unwrap(), id.clone())), "{context}"),
            Kind::Connection => {
                assert_eq!(at.connection(&id).map(|(d, _, c)| (d.common.id.clone(), c.common.id.clone())), Some((view.unwrap(), id.clone())), "{context}")
            }
            Kind::Element => assert!(at.element(&id).is_some(), "{context}: element {id}"),
            Kind::Relationship => {
                let r = at.relationship(&id).unwrap();
                assert_eq!(at.relationship_ends(&id), Some((r.kind.as_str(), r.source.as_str(), r.target.as_str())), "{context}");
            }
            Kind::Diagram => assert!(at.diagram(&id).is_some(), "{context}: view {id}"),
            Kind::Folder => assert!(at.folder(&id).is_some(), "{context}: folder {id}"),
            Kind::Model | Kind::Other => {}
        }
    }
}

const ELEMENT_TYPES: [&str; 6] = ["BusinessActor", "BusinessRole", "ApplicationComponent", "Node", "Junction", "Grouping"];

/// One random command; errors are part of the test (a refused command must leave the index alone).
fn step(ed: &mut Editor, rng: &mut Rng) -> String {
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
        26 => {
            // A whole-model replacement (a script run): the index is rebuilt.
            let xml = to_archimate_xml(ed.model()).replacen("name=\"", "name=\"x", 1);
            ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
            "replace_with".into()
        }
        27 => format!("undo {:?}", ed.undo()),
        28 => format!("redo {:?}", ed.redo()),
        _ => {
            for _ in 0..rng.below(4) {
                ed.undo();
            }
            "undo several".into()
        }
    };
    name
}

#[test]
fn the_index_stays_equal_to_a_fresh_one_through_random_commands() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        for seed in 1..=12u64 {
            let mut ed = Editor::new(from_archimate_xml(xml).unwrap(), seed);
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ f as u64);
            for i in 0..150 {
                let what = step(&mut ed, &mut rng);
                let context = format!("fixture {f}, seed {seed}, step {i}: {what}");
                let mismatches = ed.index_mismatches();
                assert!(mismatches.is_empty(), "{context}: {mismatches:?}");
                if i % 10 == 9 {
                    check_lookups(&ed, &context);
                }
            }
            check_lookups(&ed, &format!("fixture {f}, seed {seed}, end"));
        }
    }
}

#[test]
fn a_fresh_index_finds_everything_a_walk_finds() {
    for xml in FIXTURES {
        let m = from_archimate_xml(xml).unwrap();
        let ix = ModelIndex::build(&m);
        let at = Indexed { model: &m, index: &ix };
        for (id, kind, _) in pools(&m).all {
            assert_eq!(at.kind(&id), Some(kind), "{id}");
            assert_eq!(at.common(&id).map(|c| c.id.as_str()), Some(id.as_str()));
        }
        // Relationships by end, in document order after loading (as Archi's transient lists).
        for e in m.elements() {
            let out: Vec<&str> = m.relationships().filter(|r| r.source == e.common.id).map(|r| r.common.id.as_str()).collect();
            assert_eq!(at.outgoing(&e.common.id).collect::<Vec<_>>(), out);
            let into: Vec<&str> = m.relationships().filter(|r| r.target == e.common.id).map(|r| r.common.id.as_str()).collect();
            assert_eq!(at.incoming(&e.common.id).collect::<Vec<_>>(), into);
        }
        assert_eq!(at.kind("no-such-id"), None);
        assert!(at.common("no-such-id").is_none());
    }
}
