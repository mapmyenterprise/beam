//! The editor's id index (backlog 45, `src/index.rs`): through any sequence of commands, undo and
//! redo it stays equal to an index built from scratch, and lookups through it (with positions that
//! have gone stale) find the same objects as a walk over the model.

mod common;

use archimate_core::edit::Editor;
use archimate_core::from_archimate_xml;
use archimate_core::index::{Indexed, Kind, ModelIndex};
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
