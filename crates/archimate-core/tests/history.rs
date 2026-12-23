//! Change history per object (backlog 24): read from the transaction log, field by field, with
//! the value before and after, who and when; the command that restores a value; a view as it was;
//! a restored working copy keeps the history from before its base. The restore rules (24c): a
//! restore names the version it sets back, an older change counts the later ones it overwrites,
//! one field of a change to several objects and "created" are not restored.

use archimate_core::edit::{Command, EditError, Editor, Field, FieldChange, HistoryEntry, LogFile, TxKind};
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
    let rename_back = Command::Rename { id: goal.clone(), name: "Grow".into() };
    assert_eq!(rename.restore, Some(Command::Restore { reverts: 2, command: Box::new(rename_back) }));
    // Restoring one property sets only it back, the other keeps its value now.
    let owner = h[0].changes.iter().find(|c| c.key.as_deref() == Some("Owner")).unwrap();
    ed.execute(owner.restore.clone().unwrap()).unwrap();
    assert_eq!(ed.properties(&goal).unwrap(), vec![Property { key: s("Owner"), value: s("Board") }, Property { key: s("Status"), value: s("Final") }]);
    ed.execute(rename.restore.clone().unwrap()).unwrap();
    assert_eq!(ed.model().elements().find(|e| e.common.id == goal).unwrap().common.name.as_deref(), Some("Grow"));

    let h = ed.object_history(&goal);
    assert_eq!(h[0].label, "Restore Name", "a restore is a change of its own");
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

fn at(h: &[HistoryEntry], seq: u64) -> &HistoryEntry {
    h.iter().find(|e| e.seq == seq).unwrap_or_else(|| panic!("no version {seq} in the history"))
}

#[test]
fn a_restore_names_the_version_it_sets_back_and_that_change_shows_it() {
    let mut ed = editor();
    let customer = id_of(&ed, "Customer");
    ed.rename(&customer, "Client").unwrap();
    let rename = change(&ed.object_history(&customer), Field::Name).clone();
    assert_eq!(rename.later, 0, "the newest change of the name: restored without asking");
    let command = rename.restore.clone().unwrap();
    let Command::Restore { reverts: 1, command: inner } = command.clone() else { panic!("a restore of version 1: {command:?}") };
    ed.execute(command.clone()).unwrap();

    let last = ed.log().last().unwrap();
    assert_eq!((last.kind, last.restores, last.label.as_str()), (TxKind::Do, Some(1), "Restore Name"));
    assert_eq!(last.command.as_deref(), Some(&command), "an ordinary command, logged as such");
    assert_eq!(ed.history().undo.as_deref(), Some("Restore Name"));
    let h = ed.object_history(&customer);
    assert_eq!((h[0].seq, h[0].restores, h[0].label.as_str()), (2, Some(1), "Restore Name"));
    assert_eq!((h[1].restores, h[1].changes[0].restored_in), (None, Some(2)), "version 1: restored in version 2");
    assert_eq!(h[1].changes[0].restore, None, "the name is 'Customer' again");
    assert_eq!(h[0].changes[0].restored_in, None);

    // The command inside, run alone, changes the model the same way: one write path.
    let mut plain = editor();
    plain.rename(&customer, "Client").unwrap();
    plain.execute(*inner).unwrap();
    assert_eq!(plain.log()[1].ops, ed.log()[1].ops);
    assert_eq!((plain.log()[1].restores, plain.log()[1].label.as_str()), (None, "Rename"));

    // Undoing the restore is a change of its own, not a restore; version 1 keeps its mark.
    ed.undo();
    let h = ed.object_history(&customer);
    assert_eq!((h[0].kind, h[0].restores), (TxKind::Undo, None));
    assert_eq!(at(&h, 1).changes[0].restored_in, Some(2));
    assert_eq!(at(&h, 1).changes[0].later, 2, "the restore and its undo changed the name since");
}

#[test]
fn an_older_change_counts_the_later_changes_to_the_same_field_it_overwrites() {
    let mut ed = editor();
    let customer = id_of(&ed, "Customer");
    ed.rename(&customer, "Client").unwrap();
    ed.rename(&customer, "Client 1").unwrap();
    for i in 2..=12 {
        ed.rename(&customer, &format!("Client {i}")).unwrap();
    }
    ed.set_documentation(&customer, "Buys from us").unwrap(); // another field
    ed.rename(&id_of(&ed, "Order"), "Purchase").unwrap(); // another object
    let h = ed.object_history(&customer);
    assert_eq!(at(&h, 2).changes[0].later, 11, "11 later changes to Name");
    assert_eq!(at(&h, 1).changes[0].later, 12);
    assert_eq!(at(&h, 13).changes[0].later, 0);
    assert_eq!(at(&h, 14).changes[0].field, Field::Documentation);
    assert_eq!(at(&h, 14).changes[0].later, 0);
    let restore = at(&h, 2).changes[0].restore.clone().expect("offered, after a question");

    ed.execute(restore).unwrap();
    let name = |ed: &Editor| ed.model().elements().find(|e| e.common.id == customer).unwrap().common.name.clone();
    assert_eq!(name(&ed), s("Client"));
    assert_eq!(ed.log().len(), 16, "the later changes stay in the log");
    let h = ed.object_history(&customer);
    assert_eq!(at(&h, 2).changes[0].restored_in, Some(16));
    assert_eq!(at(&h, 1).changes[0].restored_in, None, "only the change it names is marked");
    assert_eq!(at(&h, 16).changes[0].later, 0);
}

/// The first two figures of the first view with their bounds.
fn two_figures(ed: &Editor) -> Vec<(String, Bounds)> {
    let view = ed.model().diagrams().next().unwrap();
    view.children.iter().filter_map(|o| Some((o.common.id.clone(), o.bounds?))).take(2).collect()
}

#[test]
fn one_field_of_a_change_to_several_objects_is_not_restored_alone() {
    let mut ed = editor();
    let view = first_view(&ed);
    let figures = two_figures(&ed);
    // Arrange: two figures in one change; then one of them alone.
    let arranged: Vec<(String, Bounds)> = figures.iter().map(|(id, b)| (id.clone(), Bounds { x: b.x + 20, ..*b })).collect();
    ed.set_bounds(&arranged).unwrap();
    ed.set_bounds(&[(figures[0].0.clone(), Bounds { y: arranged[0].1.y + 30, ..arranged[0].1 })]).unwrap();
    let h = ed.object_history(&view);
    assert_eq!(at(&h, 1).changes.len(), 2);
    assert!(at(&h, 1).changes.iter().all(|c| c.restore.is_none() && c.whole_change_only), "only the whole change (24d)");
    let alone = &at(&h, 2).changes[0];
    assert!(alone.restore.is_some() && !alone.whole_change_only);

    // A feature set on both figures, and a script run that renamed two elements: the same.
    let ids: Vec<String> = figures.iter().map(|(id, _)| id.clone()).collect();
    ed.execute(Command::SetFeature { ids, name: "labelExpression".into(), value: s("${name}") }).unwrap();
    let feature = &ed.object_history(&view)[0].changes;
    assert!(feature.iter().all(|c| c.field == Field::Feature && c.whole_change_only && c.restore.is_none()));
    let customer = id_of(&ed, "Customer");
    let xml = to_archimate_xml(ed.model()).replacen(r#"name="Customer""#, r#"name="Patron""#, 1).replacen(r#"name="Order""#, r#"name="Purchase""#, 1);
    ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
    let script = &ed.object_history(&customer)[0];
    assert_eq!(script.kind, TxKind::Replace);
    assert!(script.changes[0].whole_change_only && script.changes[0].restore.is_none());
    // A script run that changed one object only is a change to it alone.
    let xml = to_archimate_xml(ed.model()).replacen(r#"name="Patron""#, r#"name="Shopper""#, 1);
    ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
    let script = &ed.object_history(&customer)[0];
    assert!(script.changes[0].restore.is_some() && !script.changes[0].whole_change_only);
}

#[test]
fn created_is_never_reverted_from_the_history() {
    let mut ed = editor();
    let view = first_view(&ed);
    let goal = ed.create_concept("Goal", "Grow", None).unwrap();
    let figure = ed.add_to_view(&view, &goal, 40, 400, None).unwrap().diagram;
    let created: Vec<FieldChange> =
        ed.object_history(&goal).into_iter().chain(ed.object_history(&view)).flat_map(|e| e.changes).filter(|c| c.field == Field::Created).collect();
    assert_eq!(created.iter().map(|c| c.object.as_str()).collect::<Vec<_>>(), vec![goal.as_str(), figure.as_str()]);
    assert!(created.iter().all(|c| c.restore.is_none() && !c.whole_change_only), "that is Delete, with its questions");
}

#[test]
fn a_restore_refuses_a_version_not_in_the_past_and_a_restore_inside_a_restore() {
    let mut ed = editor();
    let customer = id_of(&ed, "Customer");
    ed.rename(&customer, "Client").unwrap();
    let command = Command::Rename { id: customer, name: "Customer".into() };
    let refused = |reason: &str| Err(EditError::InvalidRestore { reason: reason.into() });
    assert_eq!(ed.execute_restore(command.clone(), 0), refused("version 0 is not in the past"));
    assert_eq!(ed.execute_restore(command.clone(), 2), refused("version 2 is not in the past"));
    let nested = Command::Restore { reverts: 1, command: Box::new(command.clone()) };
    assert_eq!(ed.execute_restore(nested, 1), refused("a restore inside a restore"));
    assert_eq!(ed.version(), 1, "nothing changed");
    // From JSON, as a collaborator or a script sends it.
    let json = r#"{ "type": "restore", "reverts": 1, "command": { "type": "rename", "id": "ID", "name": "Customer" } }"#;
    let sent: Command = serde_json::from_str(&json.replace("ID", &id_of(&ed, "Client"))).unwrap();
    assert_eq!(sent, Command::Restore { reverts: 1, command: Box::new(command) });
    ed.execute(sent).unwrap();
    assert_eq!(ed.log()[1].restores, Some(1));
}

#[test]
fn the_restore_mark_is_an_optional_field_of_log_format_1() {
    let mut ed = editor();
    let customer = id_of(&ed, "Customer");
    ed.rename(&customer, "Client").unwrap();
    ed.set_documentation(&customer, "Buys from us").unwrap();
    let restore = change(&ed.object_history(&customer), Field::Name).restore.clone().unwrap();
    ed.execute(restore).unwrap();
    let json = ed.export_log();
    let file = LogFile::from_json(&json).unwrap();
    assert_eq!(file.beam_format, 1);
    assert_eq!(file.transactions.iter().map(|t| t.restores).collect::<Vec<_>>(), vec![None, None, Some(1)]);
    assert_eq!(json.matches("\"restores\"").count(), 1, "written only where set");

    // A working copy restored from the journal, and a replay, keep the mark and the label.
    let back = Editor::restore(from_archimate_xml(BASIC).unwrap(), 0, &file.transactions, None, 7).unwrap();
    assert_eq!(back.log(), ed.log());
    assert_eq!(back.object_history(&customer), ed.object_history(&customer));
    let mut replayed = editor();
    replayed.replay(&file.transactions).unwrap();
    assert_eq!((replayed.log()[2].restores, replayed.log()[2].label.as_str()), (Some(1), "Restore Name"));

    // `restores` repeats the command's version: a log without it replays to the same log. Fields
    // this Beam does not know (a newer Beam's) are skipped.
    let mut other: serde_json::Value = serde_json::from_str(&json).unwrap();
    let tx = other["transactions"][2].as_object_mut().unwrap();
    tx.remove("restores");
    tx.insert("addedLater".into(), serde_json::json!({ "any": "thing" }));
    let other = LogFile::from_json(&other.to_string()).unwrap();
    assert_eq!(other.transactions[2].restores, None);
    let back = Editor::restore(from_archimate_xml(BASIC).unwrap(), 0, &other.transactions, None, 7).unwrap();
    assert_eq!(back.log(), ed.log());
}
