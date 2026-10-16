//! Model diff (backlog 49): `patch(a, diff(a, b)) == b` for models that differ in every way the
//! editor can change them (random command sessions, both directions), for the importers' results,
//! and for reordered and restructured trees.

mod common;

use archimate_core::edit::{diff, patch, Editor, Op};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};
use common::{step, Rng, FIXTURES};

fn assert_patches(a: &Model, b: &Model, context: &str) -> Vec<Op> {
    let ops = diff(a, b);
    let patched = patch(a.clone(), ops.clone()).unwrap_or_else(|e| panic!("{context}: {e}"));
    assert_eq!(to_archimate_xml(&patched), to_archimate_xml(b), "{context}: XML");
    assert!(patched == *b, "{context}: models differ outside the XML (images, attribute order)");
    ops
}

#[test]
fn a_model_and_itself_differ_in_nothing() {
    for xml in FIXTURES {
        let m = from_archimate_xml(xml).unwrap();
        assert!(diff(&m, &m).is_empty());
    }
}

#[test]
fn random_sessions_patch_exactly_in_both_directions() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        let start = from_archimate_xml(xml).unwrap();
        for seed in 1..=15u64 {
            let mut ed = Editor::new(start.clone(), seed);
            let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ (f as u64 + 7));
            for round in 0..4 {
                for _ in 0..40 {
                    step(&mut ed, &mut rng);
                }
                let b = ed.model().clone();
                let context = format!("fixture {f}, seed {seed}, round {round}");
                assert_patches(&start, &b, &format!("{context}, forward"));
                assert_patches(&b, &start, &format!("{context}, backward"));
            }
        }
    }
}

#[test]
fn a_rename_is_one_op_not_a_new_model() {
    let a = from_archimate_xml(FIXTURES[0]).unwrap();
    let mut ed = Editor::new(a.clone(), 3);
    let id = a.elements().next().unwrap().common.id.clone();
    ed.rename(&id, "Renamed").unwrap();
    let ops = assert_patches(&a, ed.model(), "rename");
    assert_eq!(ops, vec![Op::SetName { id, name: Some("Renamed".into()) }]);
}

#[test]
fn reordered_and_restructured_trees_patch_exactly() {
    let a = from_archimate_xml(FIXTURES[0]).unwrap();
    let mut b = a.clone();
    // Folders in another order, items reversed, a view's figures reversed, a figure nested into
    // its former sibling, images and the version changed.
    b.folders.reverse();
    for f in &mut b.folders {
        f.items.reverse();
    }
    let d = b.folders.iter_mut().flat_map(|f| f.items.iter_mut()).find_map(|i| match i {
        archimate_core::Item::Diagram(d) => Some(d),
        _ => None,
    });
    let d = d.unwrap();
    d.children.reverse();
    if d.children.len() > 1 {
        let moved = d.children.remove(0);
        d.children[0].children.push(moved);
    }
    b.images.insert("images/x.png".into(), vec![1, 2, 3]);
    b.version = Some("9.9.9".into());
    assert_patches(&a, &b, "restructured");
    assert_patches(&b, &a, "restructured, back");
}

#[test]
fn importers_results_patch_exactly() {
    let base = from_archimate_xml(FIXTURES[0]).unwrap();
    let csv = |name: &str| std::fs::read_to_string(format!("{}/../../tests/fixtures/exchange/csv-update/{name}", env!("CARGO_MANIFEST_DIR"))).ok();
    let files = archimate_core::csv_import::CsvFiles { elements: csv("elements.csv"), relations: csv("relations.csv"), properties: csv("properties.csv") };
    let mut ids = archimate_core::edit::IdGen::new(5);
    let (merged, _) = archimate_core::csv_import::import_csv(&base, &files, &mut ids).unwrap();
    assert_patches(&base, &merged, "CSV import");
}
