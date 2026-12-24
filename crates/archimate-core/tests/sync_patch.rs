//! Imports, merges and script runs in a shared model (story 144, `edit/patch.rs`): two clients, one
//! change that comes from a whole new model, concurrent edits, undo and redo; what a patch does
//! alone is exactly what the replaced model says; and hostile patches.

mod common;
mod sync_net;

use archimate_core::csv_import::CsvFiles;
use archimate_core::edit::{Clip, Command, EditError, Editor, Field, NewImage, Op, Outcome, Patch, Specialization, TxKind};
use archimate_core::importer::ImportOptions;
use archimate_core::index::Kind;
use archimate_core::sync::{Authority, NoticeKind};
use archimate_core::{archive, from_archimate_xml, to_archimate_xml, Common, DiagramObject, Element, Folder, Item, Model, Property, Relationship};
use common::{Rng, FIXTURES};
use sync_net::{Net, BASIC};

const ANNA: usize = 0;
const BOB: usize = 1;

fn net() -> Net {
    Net::new(BASIC, &["anna", "bob"])
}

fn exchange(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../tests/fixtures/exchange/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// A model to merge into the fixture: two new elements, a relationship between one of them and an
/// element of the fixture, and a folder, a changed name and property on what the fixture has.
fn import_source(net: &Net) -> Model {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 4711);
    let customer = net.element(ANNA, "Customer");
    let a = ed.create_concept("BusinessActor", "Imported A", None).unwrap();
    let b = ed.create_concept("BusinessRole", "Imported B", None).unwrap();
    ed.create_relationship("AssociationRelationship", "links", &customer, &a, None).unwrap();
    ed.create_relationship("AssociationRelationship", "inner", &a, &b, None).unwrap();
    ed.set_documentation(&customer, "From the import").unwrap();
    ed.model().clone()
}

/// A script run on client `c`: `script` works on a copy, `meanwhile` is what the client does until
/// it ends.
fn run_script(net: &mut Net, c: usize, script: impl FnOnce(&mut Editor), meanwhile: impl FnOnce(&mut Net)) -> Result<usize, EditError> {
    let base = net.xml(c);
    let mut copy = Editor::new(from_archimate_xml(&base).unwrap(), 99);
    script(&mut copy);
    meanwhile(net);
    let patch = sent(copy.changes().unwrap_or_default());
    net.local(c, |ed| ed.apply_changes("Script", &copy.model().common.id, patch))
}

/// The patch as it comes out of the script's worker.
fn sent(patch: Patch) -> Patch {
    Patch::from_json(&serde_json::to_string(&patch).unwrap()).unwrap()
}

fn common<'a>(ed: &'a Editor, id: &str) -> &'a Common {
    ed.indexed().common(id).unwrap_or_else(|| panic!("{id} is gone"))
}

fn has(net: &Net, name: &str) -> bool {
    net.server.model().elements().any(|e| e.common.name.as_deref() == Some(name))
}

fn property(key: &str, value: &str) -> Property {
    Property { key: Some(key.into()), value: Some(value.into()) }
}

// ───────────────────────── each kind, with two clients ─────────────────────────

#[test]
fn a_model_import_is_one_shared_change_with_undo_and_redo() {
    let mut net = net();
    let (customer, order) = (net.element(ANNA, "Customer"), net.element(ANNA, "Order"));
    let source = import_source(&net);
    let before = to_archimate_xml(net.server.model());
    // Bob renames the element the import updates, and another one, before the import arrives.
    net.exec(BOB, Command::Rename { id: customer.clone(), name: "Client".into() }).unwrap();
    net.exec(BOB, Command::Rename { id: order.clone(), name: "Purchase".into() }).unwrap();
    net.local(ANNA, |ed| ed.import_model(&source, ImportOptions { update: true, update_all: false }).unwrap());
    net.sync(BOB);
    net.settle();
    net.assert_converged();

    let last = net.server.editor().log().last().unwrap();
    assert_eq!((last.kind, last.label.as_str(), last.author.as_str()), (TxKind::Replace, "Import Model", "anna"));
    assert_eq!(net.server.version(), 3, "the import is one transaction");
    assert!(has(&net, "Imported A") && has(&net, "Imported B"));
    // The import did not change the names, so Bob's stay; it did set the documentation.
    assert_eq!(common(net.server.editor(), &customer).name.as_deref(), Some("Client"));
    assert_eq!(common(net.server.editor(), &customer).documentation.as_deref(), Some("From the import"));
    // The history shows who changed what.
    let entry = &net.clients[BOB].ed.object_history(&customer)[0];
    assert_eq!((entry.author.as_str(), entry.label.as_str(), entry.changes[0].field), ("anna", "Import Model", Field::Documentation));

    assert_eq!(net.undo(ANNA).as_deref(), Some("Import Model"));
    net.settle();
    net.assert_converged();
    let renamed = before.replace("name=\"Customer\"", "name=\"Client\"").replace("name=\"Order\"", "name=\"Purchase\"");
    assert_eq!(to_archimate_xml(net.server.model()), renamed, "only the import is undone");
    assert_eq!(net.redo(ANNA).as_deref(), Some("Import Model"));
    net.settle();
    net.assert_converged();
    assert!(has(&net, "Imported A") && has(&net, "Purchase"));
    assert!(net.clients.iter().all(|c| c.notices.is_empty()), "nothing was left out");
}

#[test]
fn a_csv_import_is_shared_and_undone_with_what_others_attached() {
    let mut net = net();
    let csv = "\"ID\",\"Type\",\"Name\",\"Documentation\",\"Specialization\"\r\n\"csv-1\",\"BusinessActor\",\"From CSV\",\"\",\"\"\r\n\"\",\"BusinessRole\",\"No id\",\"\",\"\"\r\n";
    net.local(ANNA, |ed| ed.import_csv(&CsvFiles { elements: Some(csv.into()), relations: None, properties: None }).unwrap());
    // An element whose id the import made up has the same one everywhere.
    net.settle();
    net.assert_converged();
    let imported = net.element(BOB, "From CSV");
    let customer = net.element(BOB, "Customer");
    let relate = |source: &str, target: &str| Command::CreateRelationship {
        kind: "AssociationRelationship".into(),
        name: "Bob's".into(),
        source: source.into(),
        target: target.into(),
        folder: None,
    };
    net.exec(BOB, relate(&customer, &imported)).unwrap();
    net.exec(BOB, Command::AddToView { parent: net.view(), element: imported, x: 10, y: 900, relation: None }).unwrap();
    net.settle();
    assert_eq!(net.undo(ANNA).as_deref(), Some("Import CSV"));
    net.settle();
    net.assert_converged();
    // As for any undone creation: what Bob attached goes with it.
    assert_eq!(to_archimate_xml(net.server.model()), to_archimate_xml(&from_archimate_xml(BASIC).unwrap()));
}

#[test]
fn edits_made_while_a_script_runs_stay() {
    let mut net = net();
    let (customer, order) = (net.element(ANNA, "Customer"), net.element(ANNA, "Order"));
    let (c, o) = (customer.clone(), order.clone());
    let left_out = run_script(
        &mut net,
        ANNA,
        |ed| {
            ed.rename(&c, "Scripted").unwrap();
            ed.add_property(&c, None, "script", "1").unwrap();
            ed.create_concept("Node", "By the script", None).unwrap();
        },
        |net| {
            // The user herself, and Bob.
            net.exec(ANNA, Command::Rename { id: o.clone(), name: "Purchase".into() }).unwrap();
            net.exec(ANNA, Command::AddProperty { id: c.clone(), index: None, key: "anna".into(), value: "2".into() }).unwrap();
            net.exec(BOB, Command::AddProperty { id: c.clone(), index: None, key: "bob".into(), value: "3".into() }).unwrap();
            net.exec(BOB, Command::SetDocumentation { id: c.clone(), text: "Bob's".into() }).unwrap();
        },
    );
    assert_eq!(left_out, Ok(0));
    net.settle();
    net.assert_converged();
    let at = common(net.server.editor(), &customer);
    assert_eq!((at.name.as_deref(), at.documentation.as_deref()), (Some("Scripted"), Some("Bob's")));
    for p in [property("script", "1"), property("anna", "2"), property("bob", "3")] {
        assert!(at.properties.contains(&p), "{p:?} is missing: {:?}", at.properties);
    }
    assert!(has(&net, "Purchase") && has(&net, "By the script"));

    assert_eq!(net.undo(ANNA).as_deref(), Some("Script"));
    net.settle();
    net.assert_converged();
    let at = common(net.server.editor(), &customer);
    assert_eq!(at.name.as_deref(), Some("Customer"));
    assert!(!at.properties.contains(&property("script", "1")) && at.properties.contains(&property("bob", "3")));
    assert!(has(&net, "Purchase") && !has(&net, "By the script"));
    assert_eq!(net.redo(ANNA).as_deref(), Some("Script"));
    net.settle();
    net.assert_converged();
    assert!(common(net.server.editor(), &customer).properties.contains(&property("script", "1")) && has(&net, "By the script"));
}

#[test]
fn a_script_in_a_model_that_is_not_shared_keeps_edits_made_meanwhile() {
    let base = from_archimate_xml(BASIC).unwrap();
    let id = |name: &str| base.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone();
    let (customer, order) = (id("Customer"), id("Order"));
    let mut copy = Editor::new(base.clone(), 5);
    copy.rename(&customer, "Scripted").unwrap();
    let mut ed = Editor::new(base.clone(), 6);
    ed.rename(&order, "Purchase").unwrap();
    assert_eq!(ed.apply_changes("Script", &base.common.id, sent(copy.changes().unwrap())), Ok(0));
    assert_eq!((common(&ed, &customer).name.as_deref(), common(&ed, &order).name.as_deref()), (Some("Scripted"), Some("Purchase")));
    let last = ed.log().last().unwrap();
    assert_eq!((last.kind, last.command.is_none()), (TxKind::Replace, true), "logged as before");
    assert_eq!(ed.undo().as_deref(), Some("Script"));
    assert_eq!(common(&ed, &order).name.as_deref(), Some("Purchase"));
    ed.undo();
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&base));

    // Another model was opened while it ran: nothing happens to that one.
    let mut other = Editor::new(archimate_core::edit::empty_model(&mut archimate_core::edit::IdGen::new(3), None), 7);
    assert!(matches!(other.apply_changes("Script", &base.common.id, copy.changes().unwrap()), Err(EditError::Changed { .. })));
    assert_eq!(other.version(), 0);
}

/// Story 50: the same rules as in a shared model, one undo step, and the history shows what changed.
#[test]
fn a_script_in_a_model_that_is_not_shared_leaves_out_what_was_deleted_meanwhile() {
    let base = from_archimate_xml(BASIC).unwrap();
    let id = |name: &str| base.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone();
    let (customer, order) = (id("Customer"), id("Order"));
    let mut copy = Editor::new(base.clone(), 5);
    assert_eq!(copy.changes(), None);
    let actor = copy.create_concept("BusinessActor", "By the script", None).unwrap();
    copy.create_relationship("AssociationRelationship", "to Customer", &customer, &actor, None).unwrap();
    copy.rename(&customer, "Scripted").unwrap();
    copy.rename(&order, "Scripted order").unwrap();
    let mut ed = Editor::new(base.clone(), 6);
    ed.delete_from_model(std::slice::from_ref(&customer)).unwrap();
    let meanwhile = to_archimate_xml(ed.model());

    assert_eq!(ed.apply_changes("Script", &base.common.id, sent(copy.changes().unwrap())), Ok(2), "Customer and the relationship to it");
    let done = to_archimate_xml(ed.model());
    assert!(ed.indexed().kind(&customer).is_none() && ed.indexed().kind(&actor).is_some());
    assert!(!ed.model().relationships().any(|r| r.common.name.as_deref() == Some("to Customer")));
    let entry = &ed.object_history(&order)[0];
    let change = &entry.changes[0];
    assert_eq!((entry.label.as_str(), entry.changes.len()), ("Script", 1));
    assert_eq!((change.before.as_deref(), change.after.as_deref()), (Some("Order"), Some("Scripted order")));

    assert_eq!(ed.undo().as_deref(), Some("Script"));
    assert_eq!(to_archimate_xml(ed.model()), meanwhile);
    assert_eq!(ed.redo().as_deref(), Some("Script"));
    assert_eq!(to_archimate_xml(ed.model()), done);
    assert!(ed.index_mismatches().is_empty());
}

#[test]
fn a_script_may_nest_deeper_in_a_model_that_is_not_shared_but_not_without_end() {
    let base = from_archimate_xml(BASIC).unwrap();
    let nest = |levels: usize| {
        let mut copy = Editor::new(base.clone(), 5);
        let mut parent = base.folders[0].common.id.clone();
        for _ in 0..levels {
            parent = copy.create_folder(&parent, "deeper").unwrap();
        }
        let mut ed = Editor::new(base.clone(), 6);
        ed.apply_changes("Script", &base.common.id, sent(copy.changes().unwrap())).map(|_| ed)
    };
    let mut ed = nest(45).unwrap();
    ed.undo();
    ed.redo();
    // The working copy's log can be read again.
    let log = serde_json::to_string(ed.log()).unwrap();
    assert!(serde_json::from_str::<Vec<archimate_core::edit::LoggedTransaction>>(&log).is_ok());
    assert!(matches!(nest(60).err(), Some(EditError::InvalidPatch { .. })));
}

#[test]
fn what_a_script_sends_is_read_with_care() {
    let (deep, large) = ("[".repeat(100_000), " ".repeat(64_000_001));
    for text in ["", "null", "[]", "{", r#"{"ops":[]}"#, r#"{"ops":[{"op":"bogus"}],"before":[]}"#, &deep, &large] {
        assert!(matches!(Patch::from_json(text), Err(EditError::InvalidPatch { .. })), "{}", &text[..text.len().min(40)]);
    }
}

// ───────────────────────── conflicts ─────────────────────────

#[test]
fn what_needs_something_deleted_meanwhile_is_left_out_and_told() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let source = import_source(&net);
    net.exec(BOB, Command::DeleteFromModel { ids: vec![customer.clone()] }).unwrap();
    net.sync(BOB);
    // Anna has not heard of it: her import relates a new element to Customer and changes it.
    net.local(ANNA, |ed| ed.import_model(&source, ImportOptions { update: true, update_all: false }).unwrap());
    assert!(net.clients[ANNA].notices.is_empty(), "nothing is left out here yet");
    net.settle();
    net.assert_converged();
    assert!(has(&net, "Imported A") && has(&net, "Imported B"));
    let names: Vec<_> = net.server.model().relationships().filter_map(|r| r.common.name.clone()).collect();
    assert!(names.contains(&"inner".to_string()) && !names.contains(&"links".to_string()), "{names:?}");
    assert!(net.server.editor().indexed().kind(&customer).is_none());
    let n = &net.clients[ANNA].notices;
    // Customer (its documentation) and the relationship to it.
    assert_eq!((n.len(), n[0].kind, n[0].label.as_str(), n[0].left_out), (1, NoticeKind::Partial, "Import Model", 2));
    assert!(net.clients[BOB].notices.is_empty());
}

#[test]
fn a_patch_with_nothing_left_is_dropped() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let c = customer.clone();
    let done = run_script(
        &mut net,
        ANNA,
        |ed| ed.rename(&c, "Scripted").unwrap(),
        |net| {
            net.exec(BOB, Command::DeleteFromModel { ids: vec![c.clone()] }).unwrap();
            net.sync(BOB);
        },
    );
    assert_eq!(done, Ok(0), "Anna does not know yet");
    net.settle();
    net.assert_converged();
    let n = &net.clients[ANNA].notices;
    assert_eq!((n.len(), n[0].kind, n[0].subject.as_deref(), n[0].by.as_deref()), (1, NoticeKind::Discarded, Some("Customer"), Some("bob")));
    assert_eq!(net.server.version(), 1);
}

#[test]
fn the_same_import_by_two_users_is_in_the_model_once() {
    let mut net = net();
    let source = import_source(&net);
    for c in [ANNA, BOB] {
        net.local(c, |ed| ed.import_model(&source, ImportOptions::default()).unwrap());
    }
    net.settle();
    net.assert_converged();
    assert_eq!(net.server.model().elements().filter(|e| e.common.name.as_deref() == Some("Imported A")).count(), 1);
    assert_eq!(net.server.version(), 1, "the second one had nothing left to do");
}

#[test]
fn a_script_that_deletes_takes_what_others_attached() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let c = customer.clone();
    let bobs = |net: &mut Net| {
        let order = net.element(BOB, "Order");
        let command =
            Command::CreateRelationship { kind: "AssociationRelationship".into(), name: "Bob's".into(), source: order, target: customer.clone(), folder: None };
        let Outcome::Id(r) = net.exec(BOB, command).unwrap() else { panic!() };
        let Outcome::Id(view) = net.exec(BOB, Command::CreateView { name: "Bob's".into(), folder: None }).unwrap() else { panic!() };
        net.exec(BOB, Command::AddToView { parent: view.clone(), element: customer.clone(), x: 5, y: 5, relation: None }).unwrap();
        net.sync(BOB);
        (r, view)
    };
    let mut made = None;
    run_script(&mut net, ANNA, |ed| ed.delete_from_model(&[c]).unwrap(), |net| made = Some(bobs(net))).unwrap();
    net.settle();
    net.assert_converged();
    let (relationship, view) = made.unwrap();
    let at = net.server.editor().indexed();
    assert!(at.kind(&customer).is_none() && at.kind(&relationship).is_none());
    assert!(at.diagram(&view).unwrap().children.is_empty());

    // The undo brings back what the script deleted; Bob's relationship too, it went with it.
    net.undo(ANNA).unwrap();
    net.settle();
    net.assert_converged();
    let at = net.server.editor().indexed();
    assert!(at.kind(&customer).is_some() && at.kind(&relationship).is_some());
    assert_eq!(at.diagram(&view).unwrap().children.len(), 1);
}

#[test]
fn a_script_that_dissolves_a_folder_keeps_what_others_did_in_it() {
    let mut net = net();
    let business = net.server.model().folders.iter().find(|f| f.kind.as_deref() == Some("business")).unwrap().common.id.clone();
    let Outcome::Id(outer) = net.exec(ANNA, Command::CreateFolder { parent: business.clone(), name: "Outer".into() }).unwrap() else { panic!() };
    let Outcome::Id(inner) = net.exec(ANNA, Command::CreateFolder { parent: outer.clone(), name: "Inner".into() }).unwrap() else { panic!() };
    net.settle();
    let (o, i, b) = (outer.clone(), inner.clone(), business.clone());
    let mut role = String::new();
    run_script(
        &mut net,
        ANNA,
        |ed| {
            ed.move_to_folder(&i, &b).unwrap();
            ed.delete_folder(&o).unwrap();
        },
        |net| {
            let command = Command::CreateConcept { kind: "BusinessRole".into(), name: "Bob's".into(), folder: Some(inner.clone()) };
            let Outcome::Id(id) = net.exec(BOB, command).unwrap() else { panic!() };
            net.exec(BOB, Command::Rename { id: inner.clone(), name: "Renamed by Bob".into() }).unwrap();
            net.sync(BOB);
            role = id;
        },
    )
    .unwrap();
    net.settle();
    net.assert_converged();
    let at = net.server.editor().indexed();
    assert!(at.kind(&outer).is_none());
    assert_eq!((at.parent(&inner), at.parent(&role)), (Some(business.as_str()), Some(inner.as_str())));
    assert_eq!(at.common(&inner).unwrap().name.as_deref(), Some("Renamed by Bob"));
}

#[test]
fn specializations_of_an_import_and_of_others_are_merged() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let add = |ed: &mut Editor, name: &str| {
        let s = Specialization { id: None, name: name.into(), concept_type: "BusinessActor".into(), image_path: None };
        let Outcome::Ids(ids) = ed.execute(Command::ChangeSpecializations { specializations: vec![s], images: vec![], known: Some(vec![]) }).unwrap() else {
            panic!()
        };
        ids[0].clone()
    };
    let c = customer.clone();
    run_script(
        &mut net,
        ANNA,
        |ed| {
            let id = add(ed, "Key account");
            ed.execute(Command::SetSpecialization { ids: vec![c], specialization: Some(id) }).unwrap();
        },
        |net| {
            net.local(BOB, |ed| add(ed, "Bob's kind"));
            net.sync(BOB);
        },
    )
    .unwrap();
    net.settle();
    net.assert_converged();
    let names = |net: &Net| net.server.editor().specializations().into_iter().map(|s| (s.name, s.usage)).collect::<Vec<_>>();
    assert_eq!(names(&net), [("Bob's kind".to_string(), 0), ("Key account".to_string(), 1)]);
    net.undo(ANNA).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(names(&net), [("Bob's kind".to_string(), 0)]);
    assert_eq!(net.server.editor().specialization_of(&customer), None);
}

#[test]
fn an_undo_leaves_out_what_someone_deleted_meanwhile() {
    let mut net = net();
    let (customer, order) = (net.element(ANNA, "Customer"), net.element(ANNA, "Order"));
    let (c, o) = (customer.clone(), order.clone());
    run_script(
        &mut net,
        ANNA,
        |ed| {
            ed.rename(&c, "C2").unwrap();
            ed.rename(&o, "O2").unwrap();
        },
        |_| {},
    )
    .unwrap();
    net.settle();
    net.exec(BOB, Command::DeleteFromModel { ids: vec![order.clone()] }).unwrap();
    net.settle();
    assert_eq!(net.undo(ANNA).as_deref(), Some("Script"), "not refused because of one deleted object");
    net.settle();
    net.assert_converged();
    assert_eq!(common(net.server.editor(), &customer).name.as_deref(), Some("Customer"));
    let n = &net.clients[ANNA].notices;
    assert_eq!((n.len(), n[0].kind, n[0].left_out), (1, NoticeKind::Partial, 1));
    assert_eq!(net.redo(ANNA).as_deref(), Some("Script"));
    net.settle();
    net.assert_converged();
    assert_eq!(common(net.server.editor(), &customer).name.as_deref(), Some("C2"));
}

#[test]
fn an_import_over_the_servers_limit_is_refused_before_it_changes_anything() {
    let mut net = net();
    let source = import_source(&net);
    net.max_message = Some(1500);
    net.disconnect(ANNA, true);
    net.settle();
    let before = net.xml(ANNA);
    let refused = net.local(ANNA, |ed| ed.import_model(&source, ImportOptions::default())).unwrap_err();
    assert!(matches!(&refused, archimate_core::importer::ImportError::Refused(EditError::TooLarge { size, limit: 1500 }) if *size > 1500), "{refused:?}");
    assert_eq!(net.xml(ANNA), before);
    assert!(net.clients[ANNA].up.is_empty() && net.clients[ANNA].notices.is_empty());
    // A smaller one goes through.
    net.max_message = Some(1 << 20);
    net.disconnect(ANNA, true);
    net.settle();
    net.local(ANNA, |ed| ed.import_model(&source, ImportOptions::default())).unwrap();
    net.settle();
    net.assert_converged();
    assert!(has(&net, "Imported A"));
}

#[test]
fn an_import_made_offline_or_sent_twice_is_there_once() {
    for snapshot in [false, true] {
        let mut net = net();
        let source = import_source(&net);
        // Sent, committed, but the answer is lost.
        net.local(ANNA, |ed| ed.import_model(&source, ImportOptions::default()).unwrap());
        net.disconnect(ANNA, true);
        net.exec(BOB, Command::CreateConcept { kind: "Node".into(), name: "Bob's".into(), folder: None }).unwrap();
        net.clients[ANNA].snapshot_on_join = snapshot;
        net.settle();
        net.assert_converged();
        assert_eq!(net.server.version(), 2);
        assert!(net.clients[ANNA].notices.is_empty(), "snapshot {snapshot}: {:?}", net.clients[ANNA].notices);
    }
}

#[test]
fn a_restarted_server_has_the_import_and_can_undo_it() {
    let mut net = net();
    let source = import_source(&net);
    let start = archive::save_with_all_images(net.server.model());
    net.local(ANNA, |ed| ed.import_model(&source, ImportOptions::default()).unwrap());
    net.settle();
    let log = net.server.editor().log().to_vec();
    assert!(log[0].command.is_none(), "stored once, as ops");
    // As the store keeps it: JSON.
    let log = serde_json::from_str::<Vec<_>>(&serde_json::to_string(&log).unwrap()).unwrap();
    net.server = Authority::restore(archive::load(&start).unwrap(), 0, &log, 9).unwrap();
    net.settle();
    net.assert_converged();
    net.undo(ANNA).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(to_archimate_xml(net.server.model()), to_archimate_xml(&from_archimate_xml(BASIC).unwrap()));
}

// ───────────────────────── alone: exactly the model it was made from ─────────────────────────

/// `result` as a patch on `base` in a shared model gives `result`, and its undo gives `base`.
fn assert_exact(base: &Model, result: &Model, context: &str) {
    let mut server = Authority::new(base.clone(), 0, 1);
    let command = Command::ApplyPatch { label: "Script".into(), patch: Patch::between(base, result) };
    match server.submit("anna", "tx-1", command) {
        Err(EditError::Empty) => return assert_eq!(to_archimate_xml(base), to_archimate_xml(result), "{context}"),
        r => drop(r.unwrap_or_else(|e| panic!("{context}: {e}"))),
    }
    assert_eq!(server.editor().left_out(1), 0, "{context}: something was left out");
    assert_eq!(to_archimate_xml(server.model()), to_archimate_xml(result), "{context}");
    if server.model() != result {
        let (a, b) = (format!("{:#?}", server.model()), format!("{result:#?}"));
        let at = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or_default();
        let part = |s: &str| {
            s.lines().skip(at.saturating_sub(12)).take(24).collect::<Vec<_>>().join(
                "
",
            )
        };
        panic!(
            "{context}: the models differ outside the XML
{}
---
{}",
            part(&a),
            part(&b)
        );
    }
    assert!(server.editor().index_mismatches().is_empty(), "{context}: {:?}", server.editor().index_mismatches());
    server.undo("anna", "tx-2", 1).unwrap_or_else(|e| panic!("{context}, undo: {e}"));
    assert_eq!(server.editor().left_out(2), 0, "{context}: the undo left something out");
    assert_eq!(to_archimate_xml(server.model()), to_archimate_xml(base), "{context}: undo");
    server.redo("anna", "tx-3", 2).unwrap_or_else(|e| panic!("{context}, redo: {e}"));
    assert_eq!(to_archimate_xml(server.model()), to_archimate_xml(result), "{context}: redo");
}

fn reread(m: &Model) -> Model {
    from_archimate_xml(&to_archimate_xml(m)).unwrap()
}

#[test]
fn alone_a_patch_is_exactly_the_new_model_and_its_undo_the_old_one() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        let start = from_archimate_xml(xml).unwrap();
        for seed in 1..=25u64 {
            let mut ed = Editor::new(start.clone(), seed);
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (f as u64 + 3));
            for round in 0..3 {
                let base = reread(ed.model());
                for _ in 0..[3, 12, 40][round] {
                    common::step(&mut ed, &mut rng);
                }
                let result = reread(ed.model());
                let context = format!("fixture {f}, seed {seed}, round {round}");
                assert_exact(&base, &result, &format!("{context}, forward"));
                assert_exact(&result, &base, &format!("{context}, backward"));
            }
        }
    }
}

#[test]
fn alone_the_importers_results_are_exact() {
    let base = from_archimate_xml(BASIC).unwrap();
    let source = from_archimate_xml(&exchange("merge-source.archimate")).unwrap();
    for (update, update_all) in [(false, false), (true, false), (true, true)] {
        let (merged, _) = archimate_core::importer::import_model(&base, &source, ImportOptions { update, update_all }).unwrap();
        assert_exact(&base, &merged, &format!("merge, update {update}, all {update_all}"));
    }
}

/// The deepest nesting a patch may make still fits into the JSON a transaction is stored as.
#[test]
fn the_deepest_patch_can_be_stored_and_read_back() {
    let model = from_archimate_xml(BASIC).unwrap();
    let views = model.folders.iter().find(|f| f.kind.as_deref() == Some("diagrams")).unwrap().common.id.clone();
    let mut node = archimate_core::xml::Node { name: "metadata".into(), ..Default::default() };
    for _ in 1..8 {
        node = archimate_core::xml::Node { children: vec![node], name: "metadata".into(), ..Default::default() };
    }
    let common = |id: String| Common { id, extra_children: vec![node.clone()], ..Default::default() };
    // `depth` folders (the top-level one included), a view in the last one, `depth` groups in it.
    let build = |depth: usize| {
        let mut ops = Vec::new();
        for i in 1..depth {
            let parent = if i == 1 { views.clone() } else { format!("f{}", i - 1) };
            ops.push(Op::InsertFolder { parent, index: None, folder: Box::new(Folder { common: common(format!("f{i}")), ..Default::default() }) });
        }
        ops.push(insert(&format!("f{}", depth - 1), Item::Diagram(Box::new(archimate_core::Diagram { common: common("v".into()), ..Default::default() }))));
        for i in 0..depth {
            let parent = if i == 0 { "v".into() } else { format!("o{}", i - 1) };
            let object = DiagramObject { common: common(format!("o{i}")), kind: "Group".into(), ..Default::default() };
            ops.push(Op::InsertObject { parent, index: None, object: Box::new(object) });
        }
        Command::ApplyPatch { label: "Script".into(), patch: Patch { ops, before: vec![] } }
    };
    let mut server = Authority::new(model.clone(), 0, 1);
    assert!(matches!(server.submit("eve", "tx-0", build(21)), Err(EditError::InvalidPatch { .. })));
    server.submit("eve", "tx-1", build(20)).unwrap();
    // The whole tree in one inverse.
    server.submit("eve", "tx-2", Command::DeleteFolder { id: "f1".into() }).unwrap();
    let log = server.editor().log();
    let read: Vec<archimate_core::edit::LoggedTransaction> = log.iter().map(|t| serde_json::from_str(&serde_json::to_string(t).unwrap()).unwrap()).collect();
    assert_eq!(read, log);
    server.undo("eve", "tx-3", 2).unwrap();
    assert!(server.editor().indexed().kind("o19").is_some());
}

// ───────────────────────── hostile patches ─────────────────────────

fn element(id: &str, kind: &str) -> Item {
    Item::Element(Box::new(Element { common: Common { id: id.into(), ..Default::default() }, kind: kind.into() }))
}

fn relationship(id: &str, source: &str, target: &str) -> Item {
    let common = Common { id: id.into(), ..Default::default() };
    Item::Relationship(Box::new(Relationship { common, kind: "AssociationRelationship".into(), source: source.into(), target: target.into() }))
}

fn insert(folder: &str, item: Item) -> Op {
    Op::InsertItem { folder: folder.into(), index: Some(usize::MAX), item }
}

fn folder(parent: &str, id: &str, kind: Option<&str>) -> Op {
    let folder = Folder { common: Common { id: id.into(), ..Default::default() }, kind: kind.map(str::to_string), ..Default::default() };
    Op::InsertFolder { parent: parent.into(), index: None, folder: Box::new(folder) }
}

#[test]
fn hostile_patches_are_refused_and_change_nothing() {
    let model = from_archimate_xml(BASIC).unwrap();
    let top = |kind: &str| model.folders.iter().find(|f| f.kind.as_deref() == Some(kind)).unwrap().common.id.clone();
    let (business, views) = (top("business"), top("diagrams"));
    let customer = model.elements().next().unwrap().common.id.clone();
    let view = model.diagrams().next().unwrap().common.id.clone();
    let root = model.common.id.clone();
    let node = |name: &str| archimate_core::xml::Node { name: name.into(), ..Default::default() };
    let with_attr = |key: &str| {
        let common = Common { id: "x".into(), extra_attrs: vec![(key.into(), "v".into())], ..Default::default() };
        insert(&business, Item::Element(Box::new(Element { common, kind: "Node".into() })))
    };
    let mut deep_node = node("metadata");
    for _ in 0..40 {
        deep_node = archimate_core::xml::Node { children: vec![deep_node], ..node("metadata") };
    }
    let mut nested = vec![folder(&business, "f0", None)];
    nested.extend((1..5000).map(|i| folder(&format!("f{}", i - 1), &format!("f{i}"), None)));
    let mut full_view = model.diagrams().next().unwrap().clone();
    full_view.common.id = "copy".into();
    let figure = |kind: &str, element: Option<&str>| Op::InsertObject {
        parent: view.clone(),
        index: None,
        object: Box::new(DiagramObject {
            common: Common { id: "fig".into(), ..Default::default() },
            kind: kind.into(),
            archimate_element: element.map(str::to_string),
            ..Default::default()
        }),
    };
    let cases: Vec<(&str, Vec<Op>)> = vec![
        ("an id twice", vec![insert(&business, element("x", "Node")), insert(&business, element("x", "Node"))]),
        ("an empty id", vec![insert(&business, element("", "Node"))]),
        ("an id with a space", vec![insert(&business, element("a b", "Node"))]),
        ("an unknown type", vec![insert(&business, element("x", "Bogus"))]),
        ("a relationship as an element", vec![insert(&business, element("x", "FlowRelationship"))]),
        ("a typed attribute among the kept ones", vec![with_attr("id")]),
        ("an attribute XML does not allow", vec![with_attr("a b=\"")]),
        ("a view with figures", vec![insert(&views, Item::Diagram(Box::new(full_view)))]),
        ("a second top-level folder", vec![folder(&root, "x", None)]),
        ("a typed folder", vec![folder(&business, "x", Some("business"))]),
        ("no top-level folder", vec![Op::RemoveFolder { id: business.clone() }]),
        ("a moved top-level folder", vec![Op::MoveFolder { id: business.clone(), parent: views.clone(), index: None }]),
        ("a folder made top-level", vec![folder(&business, "x", None), Op::MoveFolder { id: "x".into(), parent: root.clone(), index: None }]),
        ("the file's version", vec![Op::SetModelVersion { version: Some("0".into()) }]),
        ("an image", vec![Op::SetImage { path: "../../etc/passwd".into(), bytes: Some(vec![1]) }]),
        ("a folder among the kept nodes", vec![Op::SetExtraChildren { id: root.clone(), children: vec![node("folder")] }]),
        ("a kept node without end", vec![Op::SetExtraChildren { id: root.clone(), children: vec![deep_node] }]),
        ("the namespace", vec![Op::SetAttr { id: root.clone(), key: "xmlns:archimate".into(), value: None }]),
        ("a concept as a kept item", vec![insert(&views, Item::Other(Box::new(node("element"))))]),
        ("folders without end", nested),
        ("a figure without an element", vec![figure("DiagramObject", None)]),
        ("a note with an element", vec![figure("Note", Some(&customer))]),
    ];
    for (what, ops) in cases {
        // From a script, in a model that is not shared.
        let mut alone = Editor::new(model.clone(), 1);
        let refused = alone.apply_changes("Script", &root, Patch { ops: ops.clone(), before: vec![] });
        assert!(refused.is_err(), "{what}, not shared");
        assert!(*alone.model() == model && alone.version() == 0 && alone.index_mismatches().is_empty(), "{what}, not shared: the model changed");

        let mut server = Authority::new(model.clone(), 0, 1);
        let refused = server.submit("eve", "tx", Command::ApplyPatch { label: "Script".into(), patch: Patch { ops, before: vec![] } });
        assert!(
            matches!(refused, Err(EditError::InvalidPatch { .. } | EditError::DuplicateId { .. } | EditError::UnknownType { .. })),
            "{what}: {:?}",
            refused.map(|a| a.ops)
        );
        assert!(*server.model() == model, "{what}: the model changed");
        assert!(server.editor().index_mismatches().is_empty(), "{what}");
    }
    let mut server = Authority::new(model.clone(), 0, 1);
    let restore = Command::Restore { reverts: 0, command: Box::new(Command::ApplyPatch { label: "x".into(), patch: Patch::default() }) };
    assert!(matches!(server.submit("eve", "tx", restore), Err(EditError::InvalidRestore { .. })));
}

#[test]
fn references_to_nothing_or_in_a_circle_are_left_out() {
    let model = from_archimate_xml(BASIC).unwrap();
    let relations = model.folders.iter().find(|f| f.kind.as_deref() == Some("relations")).unwrap().common.id.clone();
    let customer = model.elements().next().unwrap().common.id.clone();
    let view = model.diagrams().next().unwrap().common.id.clone();
    let on = model.diagrams().next().unwrap().children[0].common.id.clone();
    let line = |id: &str, target: &str| Op::InsertConnection {
        owner: on.clone(),
        index: None,
        target_index: None,
        connection: Box::new(archimate_core::Connection {
            common: Common { id: id.into(), ..Default::default() },
            source: on.clone(),
            target: target.into(),
            ..Default::default()
        }),
    };
    let ops = vec![
        insert(&relations, relationship("r-ok", &customer, &customer)),
        insert(&relations, relationship("r-dangling", &customer, "nobody")),
        insert(&relations, relationship("r-on-dangling", "r-dangling", &customer)),
        line("c-a", "c-b"),
        line("c-b", "c-a"),
        line("c-self", "c-self"),
        insert("no-folder", relationship("r-homeless", &customer, &customer)),
        // In the wrong folder: it goes where its type belongs.
        insert(&relations, element("lost", "Node")),
        Op::InsertObject {
            parent: view.clone(),
            index: Some(0),
            object: Box::new(DiagramObject {
                common: Common { id: "reference".into(), extra_attrs: vec![("model".into(), "no-view".into())], ..Default::default() },
                kind: "DiagramModelReference".into(),
                ..Default::default()
            }),
        },
        Op::MoveObject { id: "nothing".into(), parent: view, index: None },
        Op::SetProperties { id: customer.clone(), properties: vec![property("k", "v")] },
    ];
    let mut server = Authority::new(model, 0, 1);
    server.submit("eve", "tx", Command::ApplyPatch { label: "Script".into(), patch: Patch { ops, before: vec![] } }).unwrap();
    let at = server.editor().indexed();
    assert!(at.kind("r-ok").is_some());
    for id in ["r-dangling", "r-on-dangling", "c-self", "c-a", "c-b", "r-homeless", "reference", "nothing"] {
        assert!(at.kind(id).is_none(), "{id}");
    }
    assert_eq!(at.parent("lost").and_then(|f| at.folder(f)).and_then(|f| f.kind.as_deref()), Some("technology"));
    assert_eq!(server.editor().left_out(1), 8);
    // The file says the same as the model in memory.
    assert!(reread(server.model()) == *server.model());
}

/// Random edits, sent as patches with everything about them mangled: never a panic, never a model
/// with an index, a reference or a file that is wrong.
#[test]
fn mangled_patches_never_break_the_model() {
    let mut rng = Rng(0x0bad_5eed);
    let mut applied = 0;
    for round in 0..300 {
        let model = from_archimate_xml(FIXTURES[round % FIXTURES.len()]).unwrap();
        let mut ed = Editor::new(model.clone(), rng.next());
        for _ in 0..15 {
            common::step(&mut ed, &mut rng);
        }
        let mut patch = Patch::between(&model, &reread(ed.model()));
        for _ in 0..1 + rng.below(6) {
            let n = patch.ops.len();
            if n == 0 {
                break;
            }
            let (i, j) = (rng.below(n), rng.below(n));
            match rng.below(4) {
                0 => drop(patch.ops.remove(i)),
                1 => patch.ops.swap(i, j),
                2 => patch.before.clear(),
                _ => {
                    // One id for another, wherever it stands.
                    let ids: Vec<String> = common::pools(ed.model()).all.into_iter().map(|a| a.0).collect();
                    let (from, to) = (rng.pick(&ids), rng.pick(&ids));
                    let json = serde_json::to_string(&patch.ops[i]).unwrap().replace(&from, &to);
                    patch.ops[i] = serde_json::from_str(&json).unwrap();
                }
            }
        }
        let mut server = Authority::new(model.clone(), 0, 1);
        match server.submit("eve", "tx", Command::ApplyPatch { label: "Script".into(), patch }) {
            Ok(_) => applied += 1,
            Err(_) => assert!(*server.model() == model, "round {round}: refused, but changed"),
        }
        assert_sound(server.editor(), &format!("round {round}"));
        if server.version() == 1 {
            let _ = server.undo("eve", "tx-2", 1);
            assert_sound(server.editor(), &format!("round {round}, undo"));
        }
    }
    assert!(applied > 100, "{applied}");
}

/// The index is right, nothing refers to something missing, and the file reads back as the same model.
fn assert_sound(ed: &Editor, context: &str) {
    let (m, at) = (ed.model(), ed.indexed());
    assert!(ed.index_mismatches().is_empty(), "{context}: {:?}", ed.index_mismatches());
    for r in m.relationships() {
        assert!(at.is_concept(&r.source) && at.is_concept(&r.target), "{context}: relationship {} dangles", r.common.id);
    }
    for (id, kind, view) in common::pools(m).all {
        if kind == Kind::Object {
            let element = at.object(&id).unwrap().1.archimate_element.as_deref();
            assert!(element.is_none_or(|e| at.kind(e) == Some(Kind::Element)), "{context}: figure {id} shows nothing");
        }
        if kind == Kind::Connection {
            let c = at.connection(&id).unwrap().2;
            for end in [&c.source, &c.target] {
                assert_eq!(at.diagram_of(end).map(|d| &d.common.id), view.as_ref(), "{context}: connection {id} ends nowhere");
            }
            assert!(c.archimate_relationship.as_deref().is_none_or(|r| at.kind(r) == Some(Kind::Relationship)), "{context}: connection {id}");
        }
    }
    assert_eq!(to_archimate_xml(&reread(m)), to_archimate_xml(m), "{context}: the file reads back differently");
}

// ───────────────────────── other hostile commands (story 154) ─────────────────────────

fn server() -> Authority {
    Authority::new(net().server.model().clone(), 0, 1)
}

/// `command` is refused by the server and by an editor of its own, and changes nothing.
#[track_caller]
fn assert_refused(server: &mut Authority, command: Command) {
    let before = to_archimate_xml(server.model());
    let version = server.version();
    let mut own = Editor::new(server.model().clone(), 1);
    assert!(own.execute(command.clone()).is_err(), "{command:?}");
    assert!(server.submit("eve", &format!("bad-{command:?}"), command.clone()).is_err(), "{command:?}");
    assert_eq!((server.version(), to_archimate_xml(server.model())), (version, before), "{command:?}");
}

#[test]
fn names_that_would_break_the_file_are_refused_as_attributes() {
    let mut server = server();
    let model = server.model().clone();
    let element = &model.elements().next().unwrap().common.id;
    let relationship = &model.relationships().next().unwrap().common.id;
    let set = |id: &str, key: &str| Command::SetAttribute { id: id.into(), key: key.into(), value: Some("x".into()) };
    for key in ["", "a b", "a=\"1\" b", "<", "id", "name", "xsi:type", "xmlns:x"] {
        assert_refused(&mut server, set(element, key));
    }
    assert_refused(&mut server, set(relationship, "source"));
    assert_refused(&mut server, set(&model.common.id, "version"));
    server.submit("eve", "good", set(relationship, "accessType")).unwrap();
    assert_refused(&mut server, Command::Restore { reverts: 1, command: Box::new(set(element, "id")) });
    from_archimate_xml(&to_archimate_xml(server.model())).unwrap();
}

#[test]
fn a_clip_nobody_copied_is_refused() {
    let mut server = server();
    let model = server.model().clone();
    let view = model.diagrams().find(|d| d.children.iter().any(|o| !o.source_connections.is_empty())).unwrap();
    let ids: Vec<String> = view.children.iter().map(|o| o.common.id.clone()).collect();
    let clip = Editor::new(model.clone(), 1).copy(&ids).unwrap();
    assert!(!clip.connections.is_empty() && !clip.concepts.is_empty());
    let paste = |clip: Clip| Command::Paste { view: view.common.id.clone(), clip, dx: 10, dy: 10 };
    let mut bad = |change: &dyn Fn(&mut Clip)| {
        for model in [clip.model.clone(), "another".to_string()] {
            let mut clip = Clip { model, ..clip.clone() };
            change(&mut clip);
            assert_refused(&mut server, paste(clip));
        }
    };
    bad(&|c| c.connections[0].source = "nothing".into());
    bad(&|c| c.connections[0].archimate_relationship = Some("nothing".into()));
    bad(&|c| c.concepts.clear());
    bad(&|c| c.objects.push(c.objects[0].clone()));
    bad(&|c| c.objects[0].kind = "a b".into());
    bad(&|c| c.objects[0].target_connections.push("x".into()));
    bad(&|c| c.objects[0].common.extra_attrs.push(("a b".into(), "1".into())));
    bad(&|c| c.concepts.push(element("x", "Nonsense")));
    bad(&|c| c.profiles.push(archimate_core::xml::Node { name: "folder".into(), ..Default::default() }));
    server.submit("eve", "good", paste(clip.clone())).unwrap();
    server.submit("eve", "good-2", paste(Clip { model: "another".into(), ..clip })).unwrap();
    assert_sound(server.editor(), "after pasting");
}

#[test]
fn images_go_into_the_images_folder_only() {
    let mut server = server();
    let figure = server.model().diagrams().flat_map(|d| &d.children).find(|o| o.archimate_element.is_some()).unwrap().common.id.clone();
    let set = |path: &str| {
        let image = NewImage { path: path.into(), bytes: vec![1, 2, 3] };
        Command::SetFigureImage { ids: vec![figure.clone()], path: Some(path.into()), image: Some(image) }
    };
    for path in ["model.xml", "images/", "images/../model.xml", "images/a\\b.png", "/etc/x.png"] {
        assert_refused(&mut server, set(path));
    }
    server.submit("eve", "good", set("images/a.png")).unwrap();
}

/// Folders and figures one command at a time: the server stops before a stored log could not be read.
#[test]
fn nesting_by_single_commands_has_an_end_on_the_server() {
    let mut server = server();
    let model = server.model().clone();
    let mut nest = |mut parent: String, name: &str, make: &dyn Fn(&str) -> Command| {
        for i in 0..200 {
            let version = server.version();
            match server.submit("eve", &format!("{name}-{i}"), make(&parent)) {
                Ok(_) => {}
                Err(EditError::InvalidPatch { .. }) => {
                    assert_eq!(server.version(), version);
                    return i;
                }
                Err(e) => panic!("{e}"),
            }
            parent = match &server.editor().log().last().unwrap().ops[0] {
                Op::InsertFolder { folder, .. } => folder.common.id.clone(),
                Op::InsertObject { object, .. } => object.common.id.clone(),
                op => panic!("{op:?}"),
            };
        }
        panic!("no end");
    };
    let views = model.folders.iter().find(|f| f.kind.as_deref() == Some("diagrams")).unwrap().common.id.clone();
    let view = model.diagrams().next().unwrap().common.id.clone();
    // The top-level folder counts, too.
    assert_eq!(nest(views, "folder", &|p| Command::CreateFolder { parent: p.into(), name: "F".into() }), 19);
    assert_eq!(nest(view, "group", &|p| Command::CreateGroup { parent: p.into(), x: 0, y: 0, width: 400, height: 140 }), 20);
    let log = server.editor().log();
    assert_eq!(serde_json::from_str::<Vec<archimate_core::edit::LoggedTransaction>>(&serde_json::to_string(log).unwrap()).unwrap(), log);
}
