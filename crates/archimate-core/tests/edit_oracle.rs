//! Editing against real Archi: the delete cascades must produce exactly what Archi produces
//! (tests/fixtures/expected/*, from tests/build-fixture-deletes.ajs), and undo/redo must be exact.

use archimate_core::edit::{EditError, Editor};
use archimate_core::rules::{validate, Violation};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

fn assert_same_xml(actual: &str, expected: &str) {
    let (a, e) = (normalize(xml::parse(actual).unwrap()), normalize(xml::parse(expected).unwrap()));
    assert_eq!(a, e, "\n--- actual ---\n{actual}");
}

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 42)
}

fn element_id(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn view_id(m: &Model, name: &str) -> String {
    m.diagrams().find(|d| d.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

/// Diagram object in `view` that shows the element called `name`.
fn object_id(m: &Model, view: &str, name: &str) -> String {
    let el = element_id(m, name);
    let d = m.diagrams().find(|d| d.common.id == view).unwrap();
    fn find(objs: &[archimate_core::DiagramObject], el: &str) -> Option<String> {
        objs.iter().find_map(|o| {
            if o.archimate_element.as_deref() == Some(el) { Some(o.common.id.clone()) } else { find(&o.children, el) }
        })
    }
    find(&d.children, &el).unwrap()
}

fn check_scenario(expected: &str, action: impl FnOnce(&mut Editor)) {
    let mut ed = editor();
    action(&mut ed);
    let after = to_archimate_xml(ed.model());
    assert_same_xml(&after, expected);
    assert!(ed.history().dirty);

    ed.undo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
    assert!(!ed.history().dirty, "back at the save point");

    ed.redo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), expected);
}

#[test]
fn delete_element_from_model_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/delete-model-place-order.archimate"), |ed| {
        let id = element_id(ed.model(), "Place Order");
        ed.delete_from_model(&[id]).unwrap();
    });
}

#[test]
fn delete_relationship_from_model_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/delete-model-realization.archimate"), |ed| {
        let app = element_id(ed.model(), "Shop App");
        let rel = ed
            .model()
            .relationships()
            .find(|r| r.kind == "RealizationRelationship" && r.source == app)
            .unwrap()
            .common
            .id
            .clone();
        ed.delete_from_model(&[rel]).unwrap();
    });
}

#[test]
fn delete_from_view_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/delete-view-app-server.archimate"), |ed| {
        let view = view_id(ed.model(), "Main View");
        let obj = object_id(ed.model(), &view, "App Server");
        ed.delete_from_view(&view, &[obj]).unwrap();
    });
}

#[test]
fn create_element_and_connection_with_undo() {
    let mut ed = editor();
    let view = view_id(ed.model(), "Main View");
    let before = to_archimate_xml(ed.model());

    let svc = ed.create_element(&view, "BusinessService", "Ordering", 800, 40, None, None).unwrap();
    let process = object_id(ed.model(), &view, "Place Order");
    let conn = ed.create_connection(&view, &process, &svc.diagram, "RealizationRelationship").unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("New Realization"));

    let m = ed.model();
    let el = m.element(svc.concept.as_deref().unwrap()).unwrap();
    assert_eq!((el.kind.as_str(), el.common.name.as_deref()), ("BusinessService", Some("Ordering")));
    let business = m.folders.iter().find(|f| f.kind.as_deref() == Some("business")).unwrap();
    assert!(business.items.iter().any(|i| matches!(i, archimate_core::Item::Element(e) if e.common.id == el.common.id)));
    assert!(m.relationships().any(|r| Some(&r.common.id) == conn.concept.as_ref()));
    assert!(validate(m).is_empty());

    // What Beam writes must load back identically.
    let saved = to_archimate_xml(m);
    assert_eq!(&from_archimate_xml(&saved).unwrap(), m);

    ed.undo().unwrap();
    ed.undo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), &before);
    assert!(ed.undo().is_none());
}

#[test]
fn invalid_connection_is_rejected_and_changes_nothing() {
    let mut ed = editor();
    let view = view_id(ed.model(), "Main View");
    let actor = object_id(ed.model(), &view, "Customer");
    let role = object_id(ed.model(), &view, "Buyer");
    let err = ed.create_connection(&view, &actor, &role, "InfluenceRelationship").unwrap_err();
    assert_eq!(err, EditError::NotAllowed { violation: Violation::NotAllowed });
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
    assert!(ed.history().undo.is_none());
}

#[test]
fn failed_transaction_rolls_back() {
    let mut ed = editor();
    let err = ed.create_element("no-such-view", "BusinessActor", "Ghost", 0, 0, None, None).unwrap_err();
    assert_eq!(err, EditError::InvalidParent { id: "no-such-view".into() });

    // The element and its figure go in, then the ARM stage fails (Customer -> Goal: no nesting
    // relationship offered): everything must be rolled back.
    let view = view_id(ed.model(), "Main View");
    let customer = object_id(ed.model(), &view, "Customer");
    let err = ed.create_element(&customer, "Goal", "Ghost", 0, 0, None, Some("AssignmentRelationship")).unwrap_err();
    assert_eq!(err, EditError::NotOffered { kind: "AssignmentRelationship".into() });
    assert!(ed.model().elements().all(|e| e.common.name.as_deref() != Some("Ghost")));
    assert!(ed.history().undo.is_none());
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
}

#[test]
fn move_resize_and_rename_undo_in_order() {
    let mut ed = editor();
    let view = view_id(ed.model(), "Main View");
    let obj = object_id(ed.model(), &view, "Customer");
    let actor = element_id(ed.model(), "Customer");

    ed.set_bounds(&[(obj.clone(), Bounds { x: 50, y: 60, width: 120, height: 55 })]).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Move"));
    ed.set_bounds(&[(obj.clone(), Bounds { x: 50, y: 60, width: 200, height: 80 })]).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Resize"));
    ed.rename(&actor, "Client").unwrap();
    assert_eq!(ed.model().element(&actor).unwrap().common.name.as_deref(), Some("Client"));

    ed.undo();
    ed.undo();
    assert_eq!(ed.history().redo.as_deref(), Some("Resize"));
    ed.undo();
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
    // A new command after undo discards the redo branch.
    ed.rename(&actor, "Other").unwrap();
    assert!(ed.history().redo.is_none());
}

#[test]
fn ids_look_like_archi_ids() {
    let mut ed = editor();
    let view = view_id(ed.model(), "Main View");
    let c = ed.create_element(&view, "Goal", "G", 0, 0, None, None).unwrap();
    for id in [c.concept.unwrap(), c.diagram] {
        assert!(id.starts_with("id-") && id.len() == 35 && id[3..].chars().all(|ch| ch.is_ascii_hexdigit()), "{id}");
    }
}
