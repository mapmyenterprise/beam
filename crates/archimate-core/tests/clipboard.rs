//! Copy and paste after Archi's CopySnapshot (no headless oracle exists for pasting; the rules
//! are read from the source, see crates/archimate-core/src/edit/clipboard.rs).

use archimate_core::edit::{empty_model, Editor, IdGen};
use archimate_core::view::render_view;
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 21)
}

fn view(m: &Model, name: &str) -> String {
    m.diagrams().find(|d| d.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

/// Diagram object on `view` showing the element called `name`.
fn object(m: &Model, view_id: &str, name: &str) -> String {
    let d = m.diagrams().find(|d| d.common.id == view_id).unwrap();
    render_view(m, d).nodes.into_iter().find(|n| n.name == name).unwrap().id
}

fn counts(m: &Model) -> (usize, usize) {
    (m.elements().count(), m.relationships().count())
}

fn shown(m: &Model, view_id: &str) -> (usize, usize) {
    let d = m.diagrams().find(|d| d.common.id == view_id).unwrap();
    let v = render_view(m, d);
    (v.nodes.len(), v.connections.len())
}

#[test]
fn paste_onto_a_view_without_the_concepts_references_them() {
    let mut ed = editor();
    let m = ed.model().clone();
    let (main, second) = (view(&m, "Main View"), view(&m, "Second View"));
    let clip = ed.copy(&[object(&m, &main, "Customer"), object(&m, &main, "Buyer")]).unwrap();
    assert_eq!((clip.objects.len(), clip.connections.len()), (2, 1), "the connection between them comes along");

    let before = shown(&m, &second);
    let pasted = ed.paste(&second, &clip, 10, 10).unwrap();
    assert_eq!(pasted.len(), 2);
    assert_eq!(counts(ed.model()), counts(&m), "same concepts, no copies");
    assert_eq!(shown(ed.model(), &second), (before.0 + 2, before.1 + 1));
    assert_eq!(ed.history().undo.as_deref(), Some("Paste"));
}

#[test]
fn paste_onto_a_view_that_shows_them_creates_copies() {
    let mut ed = editor();
    let m = ed.model().clone();
    let main = view(&m, "Main View");
    let customer = object(&m, &main, "Customer");
    let clip = ed.copy(&[customer.clone(), object(&m, &main, "Buyer")]).unwrap();
    ed.paste(&main, &clip, 10, 10).unwrap();

    let (e, r) = counts(ed.model());
    assert_eq!((e, r), (counts(&m).0 + 2, counts(&m).1 + 1));
    let copy = ed.model().elements().find(|x| x.common.name.as_deref() == Some("Customer (copy)")).expect("named like Archi");
    let buyer_copy = ed.model().elements().find(|x| x.common.name.as_deref() == Some("Buyer (copy)")).unwrap();
    let rel = ed.model().relationships().find(|x| x.source == copy.common.id).unwrap();
    assert_eq!((rel.kind.as_str(), &rel.target), ("AssignmentRelationship", &buyer_copy.common.id));
    // New concepts go into their default folders.
    let business = ed.model().folders.iter().find(|f| f.kind.as_deref() == Some("business")).unwrap();
    assert!(business.items.iter().any(|i| matches!(i, archimate_core::Item::Element(x) if x.common.id == copy.common.id)));
    // Offset 10/10 from the original's absolute position.
    let d = ed.model().diagrams().find(|d| d.common.id == main).unwrap();
    let nodes = render_view(ed.model(), d).nodes;
    let (orig, pasted) = (nodes.iter().find(|n| n.id == customer).unwrap(), nodes.iter().find(|n| n.name == "Customer (copy)").unwrap());
    assert_eq!((pasted.x - orig.x, pasted.y - orig.y), (10.0, 10.0));

    ed.undo().unwrap();
    assert_eq!(counts(ed.model()), counts(&m));
}

#[test]
fn containers_bring_their_children_and_only_inner_connections() {
    let mut ed = editor();
    let m = ed.model().clone();
    let main = view(&m, "Main View");
    let server = object(&m, &main, "App Server");
    let clip = ed.copy(&[server.clone(), object(&m, &main, "Shop App")]).unwrap();
    assert_eq!(clip.objects.len(), 1, "Shop App is inside App Server: copied with it, not twice");
    // Only connections with both ends copied (Shop App -> Order Service is left out).
    assert!(clip.connections.iter().all(|c| {
        let ids: Vec<String> =
            clip.objects.iter().flat_map(|o| std::iter::once(o.common.id.clone()).chain(o.children.iter().map(|c| c.common.id.clone()))).collect();
        ids.contains(&c.source) && ids.contains(&c.target)
    }));
    let new_view = ed.create_view("Copy target", None).unwrap();
    ed.paste(&new_view, &clip, 0, 0).unwrap();
    let (n, _) = shown(ed.model(), &new_view);
    assert_eq!(n, 3, "App Server with Shop App and Runtime");
    assert_eq!(counts(ed.model()), counts(&m), "the view didn't show them: by reference");
}

#[test]
fn snapshot_survives_deleting_the_originals_and_pastes_into_another_model() {
    let mut ed = editor();
    let m = ed.model().clone();
    let main = view(&m, "Main View");
    let clip = ed.copy(&[object(&m, &main, "Customer"), object(&m, &main, "Buyer")]).unwrap();

    // Cut: delete the originals from the model; the clip still pastes (as new concepts).
    let ids: Vec<String> =
        ["Customer", "Buyer"].iter().map(|n| m.elements().find(|e| e.common.name.as_deref() == Some(*n)).unwrap().common.id.clone()).collect();
    ed.delete_from_model(&ids).unwrap();
    ed.paste(&main, &clip, 0, 0).unwrap();
    assert!(ed.model().elements().any(|e| e.common.name.as_deref() == Some("Customer (copy)")));

    // Another model: new concepts, names unchanged.
    let mut ids2 = IdGen::new(5);
    let mut other = Editor::new(empty_model(&mut ids2, Some("Other")), 6);
    let v = other.create_view("V", None).unwrap();
    other.paste(&v, &clip, 0, 0).unwrap();
    let names: Vec<_> = other.model().elements().filter_map(|e| e.common.name.clone()).collect();
    assert_eq!(names, vec!["Customer".to_string(), "Buyer".to_string()]);
    assert_eq!(other.model().relationships().count(), 1);
    // The result is a valid Archi file.
    from_archimate_xml(&to_archimate_xml(other.model())).unwrap();
}

#[test]
fn paste_special_on_the_same_view_refers_to_the_concepts_instead_of_copying() {
    // Archi's PasteSpecialAction with DIAGRAM_PASTE_SPECIAL_BEHAVIOR 0 (the default): by reference
    // within the model, so the view shows the same Customer and Buyer twice.
    let mut ed = editor();
    let m = ed.model().clone();
    let main = view(&m, "Main View");
    let clip = ed.copy(&[object(&m, &main, "Customer"), object(&m, &main, "Buyer")]).unwrap();
    let before = shown(&m, &main);

    // A plain paste on the same view makes copies ("… (copy)").
    let plain = ed.paste(&main, &clip, 10, 10).unwrap();
    assert_eq!(plain.len(), 2);
    assert_eq!(counts(ed.model()), (counts(&m).0 + 2, counts(&m).1 + 1));
    ed.undo().unwrap();

    let special = ed.paste_special(&main, &clip, 20, 20).unwrap();
    assert_eq!(special.len(), 2);
    assert_eq!(counts(ed.model()), counts(&m), "no new concepts");
    assert_eq!(shown(ed.model(), &main), (before.0 + 2, before.1 + 1));
    assert_eq!(ed.history().undo.as_deref(), Some("Paste"));
    ed.undo().unwrap();
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&m));

    // Into another model it still copies.
    let mut ids = IdGen::new(4);
    let mut other = Editor::new(empty_model(&mut ids, Some("Other")), 5);
    let v = other.create_view("V", None).unwrap();
    other.paste_special(&v, &clip, 0, 0).unwrap();
    assert_eq!(counts(other.model()), (2, 1));
}
