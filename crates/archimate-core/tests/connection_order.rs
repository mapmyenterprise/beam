//! Whatever was done, the file has every connection of the model, in the same order, and reading it gives the same
//! model again (backlog 178). Random sessions with many connections on connections, for one person and for a shared
//! model, where anyone's change can be undone in any order.

mod common;

use std::collections::HashSet;

use archimate_core::edit::{diff, Editor, TxKind};
use archimate_core::{from_archimate_xml, to_archimate_xml, DiagramObject, Folder, Item, Model};
use common::{objects, pools, step, Rng, FIXTURES};

const FROM_CONNECTIONS: &str = include_str!("../../../tests/fixtures/conn-from-conn.archimate");

/// Starts per fixture; `BEAM_SEEDS=1-20000 cargo test --release --test connection_order` looks longer.
fn seeds() -> std::ops::RangeInclusive<u64> {
    let given = std::env::var("BEAM_SEEDS").ok();
    let range = given.as_deref().and_then(|s| s.split_once('-')).and_then(|(from, to)| Some(from.parse().ok()?..=to.parse().ok()?));
    range.unwrap_or(1..=30)
}

/// Id and figure of every connection, in order.
fn connections(m: &Model) -> Vec<(&str, &str)> {
    let mut figures = Vec::new();
    m.diagrams().for_each(|d| objects(&d.children, &mut figures));
    figures.iter().flat_map(|o| o.source_connections.iter().map(|c| (c.common.id.as_str(), o.common.id.as_str()))).collect()
}

/// Connections in the list of a figure they do not start at, neither directly nor over others in that list.
fn strays(m: &Model) -> Vec<&str> {
    let mut figures = Vec::new();
    m.diagrams().for_each(|d| objects(&d.children, &mut figures));
    let mut out = Vec::new();
    for o in figures {
        let mut from: HashSet<&str> = HashSet::from([o.common.id.as_str()]);
        for c in &o.source_connections {
            if from.contains(c.source.as_str()) {
                from.insert(&c.common.id);
            } else {
                out.push(c.common.id.as_str());
            }
        }
    }
    out
}

/// Without what can differ from the file: the images (they are not in the XML), the order of attributes, and the lists of
/// incoming connections, which the writer completes from the connections themselves (backlog 188).
fn comparable(m: &Model) -> Model {
    fn sort(list: &mut [DiagramObject]) {
        for o in list {
            o.common.extra_attrs.sort();
            o.target_connections.clear();
            for c in &mut o.source_connections {
                c.common.extra_attrs.sort();
                c.target_connections.clear();
            }
            sort(&mut o.children);
        }
    }
    fn walk(list: &mut [Folder]) {
        for f in list {
            for item in &mut f.items {
                match item {
                    Item::Element(e) => e.common.extra_attrs.sort(),
                    Item::Relationship(r) => r.common.extra_attrs.sort(),
                    Item::Diagram(d) => sort(&mut d.children),
                    Item::Other(_) => {}
                }
            }
            walk(&mut f.folders);
        }
    }
    let mut m = Model { images: Default::default(), ..m.clone() };
    walk(&mut m.folders);
    m
}

/// A change where connections meet: one more from or to a connection, a relationship drawn again, another end.
fn tangle(ed: &mut Editor, rng: &mut Rng) -> String {
    let p = pools(ed.model());
    let ends: Vec<String> = p.objects.iter().chain(p.connections.iter().chain(&p.connections)).cloned().collect();
    let (connection, end, other) = (rng.pick(&p.connections), rng.pick(&ends), rng.pick(&p.connections));
    match rng.below(6) {
        0 => {
            let view = ed.indexed().diagram_of(&end).map(|d| d.common.id.clone()).unwrap_or_default();
            format!("create_connection {:?}", ed.create_connection(&view, &connection, &end, "AssociationRelationship").err())
        }
        1 | 2 => {
            let drawn = ed.indexed().connection(&connection).map(|(_, _, c)| (c.archimate_relationship.clone(), c.source.clone(), c.target.clone()));
            let (relationship, source, target) = drawn.unwrap_or_default();
            format!("draw again {:?}", ed.add_relationship_to_view(&relationship.unwrap_or_default(), &source, &target).err())
        }
        3 | 4 => format!("reconnect {:?}", ed.reconnect(&connection, &other, rng.below(4) > 0).err()),
        _ => format!("set_relationship_end {:?}", ed.set_relationship_end(&rng.pick(&p.relationships), &rng.pick(&p.relationships), rng.below(4) > 0).err()),
    }
}

#[test]
fn the_file_has_every_connection_in_the_order_of_the_model() {
    let (mut most, mut circles, mut undone) = (0, 0, 0);
    for (f, fixture) in FIXTURES.iter().chain([&FROM_CONNECTIONS]).enumerate() {
        for seed in seeds() {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (f as u64 + 21));
            let mut ed = Editor::new(from_archimate_xml(fixture).unwrap(), seed);
            let shared = seed % 2 == 0;
            if shared {
                ed.without_undo_stacks();
            }
            for i in 0..150 {
                let done = match rng.below(9) {
                    0..=2 => tangle(&mut ed, &mut rng),
                    3 | 4 if shared && ed.version() > 0 => {
                        let seq = 1 + rng.below(ed.version() as usize) as u64;
                        let kind = if ed.logged(seq).is_some_and(|t| t.kind == TxKind::Undo) { TxKind::Redo } else { TxKind::Undo };
                        let done = ed.revert(seq, kind);
                        undone += usize::from(done.is_ok());
                        format!("revert {seq} {done:?}")
                    }
                    _ => step(&mut ed, &mut rng),
                };
                circles += usize::from(done.contains("Circle"));
                let context = format!("fixture {f}, seed {seed}, step {i}: {done}");
                let xml = to_archimate_xml(ed.model());
                let again = from_archimate_xml(&xml).unwrap_or_else(|e| panic!("{context}: {e}"));
                assert_eq!(connections(ed.model()), connections(&again), "{context}");
                // A merged script run can leave one behind (backlog 189).
                if !ed.log().iter().any(|t| t.kind == TxKind::Replace) {
                    assert_eq!(strays(ed.model()), Vec::<&str>::new(), "{context}");
                }
                let now = comparable(ed.model());
                assert!(now == comparable(&again), "{context}: {:#?}", diff(&now, &comparable(&again)));
                assert!(to_archimate_xml(&again) == xml, "{context}: written again");
                if i % 10 == 9 {
                    assert_eq!(ed.index_mismatches(), Vec::<String>::new(), "{context}");
                }
            }
            most = most.max(connections(ed.model()).len());
        }
    }
    println!("at most {most} connections, {circles} circles refused, {undone} changes undone or redone out of order");
    assert!(seeds().count() < 10 || (circles > 0 && undone > 0));
}
