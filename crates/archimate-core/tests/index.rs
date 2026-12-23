//! The editor's index (backlog 45, 84, `src/index.rs`): through any sequence of commands, patches,
//! undo and redo it stays equal to an index built from scratch, and lookups and graph questions
//! through it (with positions that have gone stale) give what a walk over the model gives, in the
//! model's order.

mod common;

use archimate_core::edit::Editor;
use archimate_core::index::{Direction, Indexed, Kind, ModelIndex, Neighbour};
use archimate_core::{from_archimate_xml, DiagramObject, Folder, Item, Model, Relationship};
use common::{pools, step, Rng, FIXTURES};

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

type Wanted<'a> = Box<dyn Fn(&str) -> bool + 'a>;

/// The concepts whose type `wanted` accepts, from a walk.
fn walk_concepts<'m>(m: &'m Model, wanted: &dyn Fn(&str) -> bool) -> Vec<&'m str> {
    let items = m.all_folders().into_iter().flat_map(|f| &f.items);
    items
        .filter(|item| match item {
            Item::Element(e) => wanted(&e.kind),
            Item::Relationship(r) => wanted(&r.kind),
            _ => false,
        })
        .filter_map(Item::id)
        .collect()
}

fn shows(list: &[DiagramObject], concept: &str) -> bool {
    list.iter().any(|o| {
        o.archimate_element.as_deref() == Some(concept)
            || o.source_connections.iter().any(|c| c.archimate_relationship.as_deref() == Some(concept))
            || shows(&o.children, concept)
    })
}

/// The path of every folder and of every folder item, from a walk.
fn walk_paths<'m>(list: &'m [Folder], above: &[&'m str], out: &mut Vec<(&'m str, Vec<&'m str>)>) {
    for f in list {
        let path = [above, &[f.common.id.as_str()]].concat();
        out.extend(f.items.iter().filter_map(Item::id).chain([f.common.id.as_str()]).map(|id| (id, path.clone())));
        walk_paths(&f.folders, &path, out);
    }
}

/// The model as a graph: concepts by type, neighbours, views and folders are what a walk finds,
/// in the same order.
fn check_graph(at: Indexed, context: &str) {
    let m = at.model;
    let relationships: Vec<&Relationship> = m.relationships().collect();
    let mut kinds: Vec<&str> = m.elements().map(|e| e.kind.as_str()).chain(relationships.iter().map(|r| r.kind.as_str())).collect();
    kinds.sort();
    kinds.dedup();
    let mut wanted: Vec<Wanted> = vec![Box::new(|_| true), Box::new(|_| false), Box::new(|k| k.starts_with("Business"))];
    wanted.extend(kinds.iter().map(|&kind| Box::new(move |k: &str| k == kind) as Wanted));
    for wanted in &wanted {
        let expected = walk_concepts(m, wanted);
        assert_eq!(at.concepts_of(wanted).into_iter().filter_map(Item::id).collect::<Vec<_>>(), expected, "{context}: concepts by type");
        assert_eq!(at.count_of(wanted), expected.len(), "{context}: count by type");
    }
    for concept in walk_concepts(m, &|_| true) {
        for only in [None, Some("AssociationRelationship")] {
            let accepts = |kind: &str| only.is_none_or(|o| o == kind);
            let followed = || relationships.iter().filter(|r| accepts(&r.kind));
            let out: Vec<Neighbour> =
                followed().filter(|r| r.source == concept).map(|r| Neighbour { relationship: &r.common.id, kind: &r.kind, other: &r.target }).collect();
            let into: Vec<Neighbour> =
                followed().filter(|r| r.target == concept).map(|r| Neighbour { relationship: &r.common.id, kind: &r.kind, other: &r.source }).collect();
            assert_eq!(at.neighbours(concept, Direction::Out, accepts), out, "{context}: from {concept}");
            assert_eq!(at.neighbours(concept, Direction::In, accepts), into, "{context}: to {concept}");
            assert_eq!(at.neighbours(concept, Direction::Both, accepts), [out, into].concat(), "{context}: at {concept}");
        }
        let views: Vec<&str> = m.diagrams().filter(|d| shows(&d.children, concept)).map(|d| d.common.id.as_str()).collect();
        assert_eq!(at.views_showing(concept).iter().map(|d| d.common.id.as_str()).collect::<Vec<_>>(), views, "{context}: views of {concept}");
    }
    let mut paths = Vec::new();
    walk_paths(&m.folders, &[], &mut paths);
    for (id, path) in paths {
        assert_eq!(at.folder_path(id).iter().map(|f| f.common.id.as_str()).collect::<Vec<_>>(), path, "{context}: folders of {id}");
    }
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
                    check_graph(ed.indexed(), &context);
                }
            }
        }
    }
}

/// In a model this size the concepts of a rare type are looked up by id instead of found on a walk.
#[test]
fn rare_types_come_in_model_order_however_they_were_moved() {
    let mut ed = Editor::new(from_archimate_xml(FIXTURES[0]).unwrap(), 5);
    let mut rng = Rng(77);
    let top = |kind: &str| ed.model().folders.iter().find(|f| f.kind.as_deref() == Some(kind)).unwrap().common.id.clone();
    // Each concept can only be in the folders of its layer.
    let mut layers = [vec![top("business")], vec![top("motivation")]];
    for i in 0..12 {
        let layer = &mut layers[i % 2];
        let parent = rng.pick(layer);
        layer.push(ed.create_folder(&parent, &format!("Folder {i}")).unwrap());
    }
    let mut concepts = Vec::new();
    for i in 0..600 {
        // Goals are rare, business actors are not.
        let (kind, layer) = if i % 60 == 7 { ("Goal", 1) } else { ("BusinessActor", 0) };
        concepts.push((ed.create_concept(kind, &format!("{kind} {i}"), Some(&rng.pick(&layers[layer]))).unwrap(), layer));
    }
    let goals: Vec<usize> = (0..concepts.len()).filter(|i| concepts[*i].1 == 1).collect();
    for i in 0..600 {
        let any = if rng.below(2) == 0 { goals[rng.below(goals.len())] } else { rng.below(concepts.len()) };
        let (concept, layer) = &concepts[any];
        match rng.below(8) {
            0 | 1 => drop(ed.undo()),
            2 => drop(ed.redo()),
            3 => drop(ed.delete_from_model(std::slice::from_ref(concept))),
            _ => drop(ed.move_to_folder(concept, &rng.pick(&layers[*layer]))),
        }
        if i % 40 == 39 {
            assert_eq!(ed.index_mismatches(), Vec::<String>::new(), "step {i}");
            check_graph(ed.indexed(), &format!("step {i}"));
            let (rare, all) = (ed.indexed().count_of(|k| k == "Goal"), ed.indexed().count_of(|_| true));
            assert!(rare > 1 && rare < all / 32, "step {i}: {rare} of {all} must take the lookup");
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
        check_graph(at, "fresh");
        assert_eq!(at.kind("no-such-id"), None);
        assert!(at.common("no-such-id").is_none());
    }
}
