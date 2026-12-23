//! The model tree's commands against real Archi (stories 93, 102).
//!
//! Delete: tests/build-fixture-tree-delete.ajs builds tree-delete-before.archimate and deletes a
//! concept, a view and two user folders with jArchi (each `delete()` does what the tree's Delete
//! does for that object); one `DeleteModelObjects` must give tree-delete.archimate.
//!
//! Move: tests/build-fixture-tree-move.ajs moves several objects with jArchi `folder.add` (the same
//! remove-and-append as the tree's drag and drop and Paste); one `MoveItemsToFolder` per target.

use archimate_core::edit::{Command, EditError, Editor};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const BEFORE: &str = include_str!("../../../tests/fixtures/expected/tree-delete-before.archimate");
const AFTER: &str = include_str!("../../../tests/fixtures/expected/tree-delete.archimate");

fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

fn assert_same_xml(actual: &str, expected: &str) {
    let (a, e) = (normalize(xml::parse(actual).unwrap()), normalize(xml::parse(expected).unwrap()));
    assert_eq!(a, e, "\n--- actual ---\n{actual}");
}

fn element(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn view(m: &Model, name: &str) -> String {
    m.diagrams().find(|d| d.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn folder(m: &Model, name: &str) -> String {
    m.all_folders().into_iter().find(|f| f.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

#[test]
fn tree_delete_matches_archi_in_one_step() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 7);
    let m = ed.model().clone();
    let ids = vec![
        element(&m, "Order"),
        view(&m, "Lonely"),
        folder(&m, "Doomed"),
        folder(&m, "Doomed Views"),
        // Inside a selected folder: goes with it.
        folder(&m, "Inner"),
        // Archi's canDelete skips top-level folders and the model.
        folder(&m, "Business"),
        m.common.id.clone(),
    ];
    // The views Archi warns about: Order and Temp Actor are on Main View, Lonely is referenced on
    // Second View, Detail on Main View.
    assert_eq!(ed.views_referencing(&ids), vec![view(&m, "Main View"), view(&m, "Second View")]);
    assert_eq!(ed.views_referencing(&[element(&m, "Inner Role")]), Vec::<String>::new());

    ed.execute(Command::DeleteModelObjects { ids }).unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), AFTER);
    assert_eq!(ed.history().undo.as_deref(), Some("Delete"));
    assert!(ed.index_mismatches().is_empty(), "{:?}", ed.index_mismatches());

    ed.undo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), BEFORE);
    assert!(ed.undo().is_none(), "one undo step");
    ed.redo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), AFTER);
    assert!(ed.index_mismatches().is_empty());
}

#[test]
fn tree_moves_match_archi_one_step_each() {
    const BEFORE: &str = include_str!("../../../tests/fixtures/expected/tree-move-before.archimate");
    const AFTER: &str = include_str!("../../../tests/fixtures/expected/tree-move.archimate");
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 9);
    let m = ed.model().clone();
    let rel = |name: Option<&str>, kind: &str| m.relationships().find(|r| r.kind == kind && r.common.name.as_deref() == name).unwrap().common.id.clone();
    let actors = folder(&m, "Actors");
    // Skipped like Archi's Paste does: a goal (another top-level folder), the target itself, a
    // top-level folder.
    let ids = vec![element(&m, "Customer"), element(&m, "Grow Revenue"), actors.clone(), element(&m, "Buyer"), folder(&m, "Business"), folder(&m, "Moved")];
    ed.move_items_to_folder(&ids, &actors).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Move Elements"));
    // Already there: nothing to move.
    assert_eq!(ed.move_items_to_folder(&[element(&m, "Customer")], &actors), Err(EditError::InvalidParent { id: actors.clone() }));
    // A folder can't go below itself.
    assert!(ed.move_items_to_folder(std::slice::from_ref(&actors), &folder(&m, "Sub")).is_err());
    ed.move_items_to_folder(&[rel(Some("performs"), "AssignmentRelationship"), rel(None, "AccessRelationship")], &folder(&m, "Rels")).unwrap();
    ed.execute(Command::MoveItemsToFolder { ids: vec![view(&m, "Second View")], folder: folder(&m, "Old Views") }).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Move"));
    assert_same_xml(&to_archimate_xml(ed.model()), AFTER);
    assert!(ed.index_mismatches().is_empty(), "{:?}", ed.index_mismatches());

    for _ in 0..3 {
        ed.undo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), BEFORE);
    assert!(ed.undo().is_none(), "one undo step per move");
}

#[test]
fn tree_delete_refuses_unknown_ids_and_nothing_to_delete() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 8);
    let m = ed.model().clone();
    assert_eq!(ed.delete_model_objects(&["nope".into()]), Err(EditError::NotFound { id: "nope".into() }));
    // Only top-level folders: nothing Archi would delete.
    assert_eq!(ed.delete_model_objects(&[folder(&m, "Business"), folder(&m, "Views")]), Err(EditError::Empty));
    assert!(ed.history().undo.is_none());
}
