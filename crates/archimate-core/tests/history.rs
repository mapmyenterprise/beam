//! Change history per object (backlog 24): read from the transaction log, field by field, with
//! the value before and after, who and when; the command that restores a value; a view as it was;
//! a restored working copy keeps the history from before its base.

use archimate_core::edit::{Command, Editor, Field, FieldChange, HistoryEntry, TxKind};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Property};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn clock() -> i64 {
    1_760_000_000_000
}

fn editor() -> Editor {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 42);
    ed.set_author("Anna");
    ed.set_clock(clock);
    ed
}

fn id_of(ed: &Editor, name: &str) -> String {
    ed.model().elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn first_view(ed: &Editor) -> String {
    ed.model().diagrams().next().unwrap().common.id.clone()
}

type Row = (String, Field, Option<String>, Option<String>, Option<String>);

/// The changes of each entry as `(label, field, key, before, after)`, newest first.
fn rows(h: &[HistoryEntry]) -> Vec<Row> {
    h.iter().flat_map(|e| e.changes.iter().map(|c| (e.label.clone(), c.field, c.key.clone(), c.before.clone(), c.after.clone()))).collect()
}

fn s(v: &str) -> Option<String> {
    Some(v.to_string())
}

#[test]
fn an_element_shows_each_field_change_with_before_after_author_and_time() {
    let mut ed = editor();
    let goal = ed.create_concept("Goal", "Grow", None).unwrap();
    ed.rename(&goal, "Grow more").unwrap();
    ed.set_documentation(&goal, "Ten percent a year").unwrap();
    ed.add_property(&goal, None, "Owner", "").unwrap();
    ed.set_property_value(&goal, 0, "CEO").unwrap();
    ed.rename(&id_of(&ed, "Customer"), "Client").unwrap(); // another object: not in this history

    let h = ed.object_history(&goal);
    assert_eq!(
        rows(&h).into_iter().map(|(_, f, k, b, a)| (f, k, b, a)).collect::<Vec<_>>(),
        vec![
            (Field::Property, s("Owner"), s(""), s("CEO")),
            (Field::Property, s("Owner"), None, s("")),
            (Field::Documentation, None, None, s("Ten percent a year")),
            (Field::Name, None, s("Grow"), s("Grow more")),
            (Field::Created, None, None, s("Grow")),
        ]
    );
    assert!(h.iter().all(|e| e.author == "Anna" && e.time == clock() && e.kind == TxKind::Do));
    assert_eq!(h.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![5, 4, 3, 2, 1], "newest first");
    assert!(h.iter().flat_map(|e| &e.changes).all(|c| c.object == goal && c.object_name.as_deref() == Some("Grow more")));
}

fn change(h: &[HistoryEntry], field: Field) -> &FieldChange {
    h.iter().flat_map(|e| &e.changes).find(|c| c.field == field).unwrap_or_else(|| panic!("no {field:?} change"))
}

#[test]
fn a_change_restores_the_value_before_until_the_object_holds_it_again() {
    let mut ed = editor();
    let goal = ed.create_concept("Goal", "Grow", None).unwrap();
    ed.rename(&goal, "Grow more").unwrap();
    ed.set_documentation(&goal, "Ten percent").unwrap();
    ed.set_properties(&goal, vec![Property { key: s("Owner"), value: s("Board") }, Property { key: s("Status"), value: s("Draft") }]).unwrap();
    ed.set_properties(&goal, vec![Property { key: s("Owner"), value: s("CEO") }, Property { key: s("Status"), value: s("Final") }]).unwrap();

    let h = ed.object_history(&goal);
    let rename = change(&h, Field::Name);
    assert_eq!(rename.restore, Some(Command::Rename { id: goal.clone(), name: "Grow".into() }));
    // Restoring one property sets only it back, the other keeps its value now.
    let owner = h[0].changes.iter().find(|c| c.key.as_deref() == Some("Owner")).unwrap();
    ed.execute(owner.restore.clone().unwrap()).unwrap();
    assert_eq!(ed.properties(&goal).unwrap(), vec![Property { key: s("Owner"), value: s("Board") }, Property { key: s("Status"), value: s("Final") }]);
    ed.execute(rename.restore.clone().unwrap()).unwrap();
    assert_eq!(ed.model().elements().find(|e| e.common.id == goal).unwrap().common.name.as_deref(), Some("Grow"));

    let h = ed.object_history(&goal);
    assert_eq!(h[0].label, "Rename", "a restore is a change of its own");
    assert_eq!(change(&h[1..], Field::Name).restore, None, "the name is 'Grow' again: nothing to restore");
    assert!(change(&h, Field::Documentation).restore.is_some(), "the documentation before was empty");

    ed.delete_from_model(std::slice::from_ref(&goal)).unwrap();
    let h = ed.object_history(&goal);
    assert_eq!(h[0].changes[0].field, Field::Deleted);
    assert_eq!(h[0].changes[0].before, s("Grow"));
    assert!(h.iter().flat_map(|e| &e.changes).all(|c| c.restore.is_none()), "a deleted object has nothing to restore");
}

#[test]
fn a_view_shows_its_figures_changes_deleted_ones_too_and_how_it_was() {
    let mut ed = editor();
    let view = first_view(&ed);
    let actor = ed.create_concept("BusinessActor", "Supplier", None).unwrap();
    let figure = ed.add_to_view(&view, &actor, 40, 400, None).unwrap().diagram;
    let placed = ed.version();
    ed.set_bounds(&[(figure.clone(), Bounds { x: 60, y: 420, width: 120, height: 55 })]).unwrap();
    ed.delete_from_view(&view, std::slice::from_ref(&figure)).unwrap();

    let h = ed.object_history(&view);
    let fields: Vec<(Field, &str)> = h.iter().flat_map(|e| e.changes.iter().map(|c| (c.field, c.object.as_str()))).collect();
    assert_eq!(fields, vec![(Field::Deleted, figure.as_str()), (Field::Bounds, figure.as_str()), (Field::Created, figure.as_str())]);
    let bounds = change(&h, Field::Bounds);
    assert_eq!((bounds.before.as_deref(), bounds.after.as_deref()), (Some("40, 400 (120 × 55)"), Some("60, 420 (120 × 55)")));
    assert!(h.iter().flat_map(|e| &e.changes).all(|c| c.object_name.as_deref() == Some("Supplier")), "a figure is named after its concept");
    assert!(h.iter().flat_map(|e| &e.changes).all(|c| c.object_kind.as_deref() == Some("BusinessActor")), "and has its type");
    assert!(bounds.restore.is_none(), "the figure is gone");
    assert!(ed.object_history(&actor).iter().all(|e| e.changes.iter().all(|c| c.object == actor)), "the concept's history has no figures");

    // The view as it was after the figure was placed: there, at its first position.
    let then = ed.model_at(placed).unwrap();
    let d = then.diagrams().find(|d| d.common.id == view).unwrap();
    let o = d.children.iter().find(|o| o.common.id == figure).expect("the figure was on the view");
    assert_eq!(o.bounds.as_ref().map(|b| (b.x, b.y)), Some((40, 400)));
    assert_eq!(to_archimate_xml(&ed.model_at(0).unwrap()), to_archimate_xml(&from_archimate_xml(BASIC).unwrap()), "version 0 is the model as opened");
    assert_eq!(to_archimate_xml(&ed.model_at(ed.version()).unwrap()), to_archimate_xml(ed.model()));
    assert!(ed.model_at(ed.version() + 1).is_none());
}

#[test]
fn a_folder_shows_what_was_added_to_it_and_taken_out() {
    let mut ed = editor();
    let business = ed.model().folders.iter().find(|f| f.kind.as_deref() == Some("business")).unwrap().common.id.clone();
    let sub = ed.create_folder(&business, "Partners").unwrap();
    let actor = ed.create_concept("BusinessActor", "Supplier", Some(&sub)).unwrap();
    ed.move_to_folder(&actor, &business).unwrap();

    let h = ed.object_history(&sub);
    assert_eq!(
        rows(&h).into_iter().map(|(_, f, _, b, a)| (f, b, a)).collect::<Vec<_>>(),
        vec![(Field::Removed, s("Supplier"), None), (Field::Added, None, s("Supplier")), (Field::Created, None, s("Partners"))]
    );
    let moved = change(&ed.object_history(&actor), Field::Folder).clone();
    assert_eq!((moved.before, moved.after), (s("Partners"), s("Business")));
}

#[test]
fn undo_redo_and_a_script_run_are_changes_too() {
    let mut ed = editor();
    let customer = id_of(&ed, "Customer");
    ed.rename(&customer, "Client").unwrap();
    ed.undo();
    ed.redo();
    let xml = to_archimate_xml(ed.model()).replacen(r#"name="Client""#, r#"name="Patron""#, 1);
    ed.replace_with("Script", from_archimate_xml(&xml).unwrap());

    let h = ed.object_history(&customer);
    let summary: Vec<(TxKind, Option<String>, Option<String>)> = h.iter().map(|e| (e.kind, e.changes[0].before.clone(), e.changes[0].after.clone())).collect();
    assert_eq!(
        summary,
        vec![
            (TxKind::Replace, s("Client"), s("Patron")),
            (TxKind::Redo, s("Customer"), s("Client")),
            (TxKind::Undo, s("Client"), s("Customer")),
            (TxKind::Do, s("Customer"), s("Client")),
        ]
    );
}

#[test]
fn a_restored_working_copy_keeps_the_history_from_before_its_base() {
    let mut ed = editor();
    let customer = id_of(&ed, "Customer");
    ed.rename(&customer, "Client").unwrap();
    ed.rename(&customer, "Patron").unwrap();
    let base_version = ed.version();
    let base = from_archimate_xml(&to_archimate_xml(ed.model())).unwrap();
    ed.rename(&customer, "Buyer").unwrap();

    let back = Editor::restore(base.clone(), base_version, ed.log(), None, 7).unwrap();
    assert_eq!(back.log(), ed.log());
    assert_eq!(back.object_history(&customer), ed.object_history(&customer));
    assert_eq!(to_archimate_xml(&back.model_at(0).unwrap()), to_archimate_xml(&from_archimate_xml(BASIC).unwrap()));
    let mut back = back;
    assert_eq!(back.undo().as_deref(), Some("Rename"));
    assert_eq!(back.undo(), None, "only the change after the base is on the undo stack");

    // Without the entries before the base, the history starts at the base.
    let short = Editor::restore(base.clone(), base_version, &ed.log()[base_version as usize..], None, 7).unwrap();
    assert_eq!(short.object_history(&customer).len(), 1);
    assert!(short.model_at(0).is_none());
    // A gap before the base: the history reaches back to it.
    let gap: Vec<_> = ed.log().iter().filter(|t| t.seq != 1).cloned().collect();
    let partial = Editor::restore(base, base_version, &gap, None, 7).unwrap();
    assert_eq!(partial.object_history(&customer).len(), 2);
}
