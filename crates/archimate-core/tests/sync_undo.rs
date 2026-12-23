//! Per-user undo and redo with several users (backlog 19.6, docs/collaboration-concept.md §3.6):
//! Ctrl+Z undoes only your own changes, computed against the current model; field changes are set
//! back (even over a later change by someone else), creations are deleted with the cascade,
//! and an undo that needs something deleted meanwhile is skipped with the reason.

mod sync_net;

use archimate_core::edit::{BoundsChange, Command, EditError, Outcome, TxKind};
use archimate_core::sync::{Authority, ClientMsg, NoticeKind};
use archimate_core::{from_archimate_xml, to_archimate_xml};
use sync_net::{Net, BASIC};

const ANNA: usize = 0;
const BOB: usize = 1;

fn net() -> Net {
    Net::new(BASIC, &["anna", "bob"])
}

fn name(net: &Net, id: &str) -> Option<String> {
    net.server.editor().indexed().common(id).and_then(|c| c.name.clone())
}

fn rename(id: &str, name: &str) -> Command {
    Command::Rename { id: id.into(), name: name.into() }
}

fn moved(net: &Net, figure: &str, x: i32) -> Command {
    let b = net.server.editor().indexed().object(figure).unwrap().1.bounds.unwrap();
    Command::SetBounds { changes: vec![BoundsChange { id: figure.into(), x, y: b.y, width: b.width, height: b.height }] }
}

#[test]
fn undo_after_a_concurrent_delete_is_skipped_with_the_reason() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let figure = net.figure(ANNA, &customer);
    net.exec(ANNA, moved(&net, &figure, 400)).unwrap();
    net.settle();
    let move_version = net.server.version();
    net.exec(BOB, Command::DeleteFromModel { ids: vec![customer.clone()] }).unwrap();
    net.settle();

    assert_eq!(net.undo(ANNA), None, "nothing to undo any more");
    assert!(net.clients[ANNA].up.is_empty(), "a skipped undo is not sent");
    let n = &net.clients[ANNA].notices;
    assert_eq!(n.len(), 1, "{n:?}");
    // "Can't undo Move: 'Customer' was deleted by Bob."
    assert_eq!((n[0].kind, n[0].label.as_str(), n[0].subject.as_deref(), n[0].by.as_deref()), (NoticeKind::UndoSkipped, "Move", Some("Customer"), Some("bob")));
    assert_eq!(n[0].error, EditError::NotFound { id: figure.clone() });
    assert_eq!(net.clients[ANNA].sync.history(&net.clients[ANNA].ed).undo, None, "it left the undo stack");
    net.settle();
    net.assert_converged();

    // The server says the same when asked directly.
    let before = to_archimate_xml(net.server.model());
    assert_eq!(net.server.undo("anna", "tx-late", move_version), Err(EditError::NotFound { id: figure }));
    assert_eq!(to_archimate_xml(net.server.model()), before);
}

#[test]
fn undo_of_a_create_cascades_to_what_others_attached() {
    let mut net = net();
    let view = net.view();
    let created = net
        .exec(
            ANNA,
            Command::CreateElement { parent: view.clone(), kind: "BusinessActor".into(), name: "Supplier".into(), x: 40, y: 600, size: None, relation: None },
        )
        .unwrap();
    let Outcome::Created(supplier) = created else { panic!() };
    net.settle();
    // Bob connects Customer to Anna's new actor, and puts it on a view of his own.
    let customer_figure = net.figure(BOB, &net.element(BOB, "Customer"));
    let connection = net
        .exec(
            BOB,
            Command::CreateConnection { view: view.clone(), source: customer_figure, target: supplier.diagram.clone(), kind: "AssociationRelationship".into() },
        )
        .unwrap();
    let Outcome::Created(connection) = connection else { panic!() };
    let Outcome::Id(bobs_view) = net.exec(BOB, Command::CreateView { name: "Bob's".into(), folder: None }).unwrap() else { panic!() };
    let concept = supplier.concept.clone().unwrap();
    let Outcome::Created(on_bobs) = net.exec(BOB, Command::AddToView { parent: bobs_view, element: concept.clone(), x: 10, y: 10, relation: None }).unwrap()
    else {
        panic!()
    };
    net.settle();

    assert_eq!(net.undo(ANNA).as_deref(), Some("New Business Actor"));
    net.settle();
    net.assert_converged();
    let at = net.server.editor().indexed();
    for id in [&concept, &supplier.diagram, connection.concept.as_ref().unwrap(), &connection.diagram, &on_bobs.diagram] {
        assert!(at.kind(id).is_none(), "{id} is still there");
    }
    let undo = net.server.editor().log().last().unwrap();
    assert_eq!((undo.kind, undo.author.as_str(), undo.label.as_str()), (TxKind::Undo, "anna", "New Business Actor"));
}

#[test]
fn an_undo_never_touches_another_users_change() {
    let mut net = net();
    let (customer, order) = (net.element(ANNA, "Customer"), net.element(ANNA, "Order"));
    net.exec(ANNA, rename(&customer, "Client")).unwrap();
    net.exec(BOB, rename(&order, "Purchase")).unwrap();
    net.settle();
    // Bob's change is the newest in the model, but Anna's Ctrl+Z is about her own.
    assert_eq!(net.undo(ANNA).as_deref(), Some("Rename"));
    net.settle();
    net.assert_converged();
    assert_eq!(name(&net, &customer).as_deref(), Some("Customer"));
    assert_eq!(name(&net, &order).as_deref(), Some("Purchase"));
    assert_eq!(net.undo(ANNA), None, "Anna has nothing else to undo");
    assert_eq!(name(&net, &order).as_deref(), Some("Purchase"));
}

#[test]
fn an_undo_sets_a_field_back_even_over_a_later_change() {
    // As in Figma (concept §3.6): the field gets the value from before the undone change.
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, rename(&customer, "Client")).unwrap();
    net.settle();
    net.exec(BOB, rename(&customer, "Buyer 2")).unwrap();
    net.settle();
    net.undo(ANNA).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(name(&net, &customer).as_deref(), Some("Customer"));
}

#[test]
fn only_your_own_changes_can_be_undone() {
    let mut a = Authority::new(from_archimate_xml(BASIC).unwrap(), 0, 1);
    let customer = a.model().elements().find(|e| e.common.name.as_deref() == Some("Customer")).unwrap().common.id.clone();
    let v = a.submit("anna", "tx-a", rename(&customer, "Client")).unwrap().version;
    assert_eq!(a.undo("bob", "tx-b", v), Err(EditError::NotUndoable { seq: v }));
    assert_eq!(a.redo("anna", "tx-c", v), Err(EditError::NotUndoable { seq: v }), "a redo steps over an undo only");
    assert_eq!(a.undo("anna", "tx-d", 99), Err(EditError::NotUndoable { seq: 99 }), "not in the log");
    let undone = a.undo("anna", "tx-e", v).unwrap();
    assert_eq!((undone.kind, undone.of, undone.tx.as_str()), (TxKind::Undo, Some(v), "tx-e"));
    // A resent undo is answered again, not done twice.
    assert_eq!(a.undo("anna", "tx-e", v).unwrap(), undone);
    let redone = a.redo("anna", "tx-f", undone.version).unwrap();
    assert_eq!((redone.kind, redone.of), (TxKind::Redo, Some(undone.version)));
    assert_eq!(a.model().elements().find(|e| e.common.id == customer).unwrap().common.name.as_deref(), Some("Client"));
}

#[test]
fn redo_steps_forward_again_with_the_same_ids() {
    let mut net = net();
    let view = net.view();
    let Outcome::Created(created) = net
        .exec(ANNA, Command::CreateElement { parent: view, kind: "BusinessRole".into(), name: "Clerk".into(), x: 600, y: 40, size: None, relation: None })
        .unwrap()
    else {
        panic!()
    };
    net.settle();
    let after_create = net.xml(ANNA);
    assert_eq!(net.undo(ANNA).as_deref(), Some("New Business Role"));
    let history = net.clients[ANNA].sync.history(&net.clients[ANNA].ed);
    assert_eq!((history.undo, history.redo.as_deref()), (None, Some("New Business Role")));
    net.settle();
    assert!(net.server.editor().indexed().kind(&created.diagram).is_none());
    assert_eq!(net.redo(ANNA).as_deref(), Some("New Business Role"));
    net.settle();
    net.assert_converged();
    assert_eq!(net.xml(ANNA), after_create, "the same element and figure, same ids, same place");
    // Bob sees Anna's undo and redo as such in his history.
    let kinds: Vec<TxKind> = net.clients[BOB].ed.log().iter().map(|t| t.kind).collect();
    assert_eq!(kinds, [TxKind::Do, TxKind::Undo, TxKind::Redo]);
}

#[test]
fn an_undo_waits_until_the_change_it_reverts_is_confirmed() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, rename(&customer, "Client")).unwrap();
    // Ctrl+Z at once: undone here, but the message needs the change's version first.
    assert_eq!(net.undo(ANNA).as_deref(), Some("Rename"));
    assert_eq!(net.clients[ANNA].ed.indexed().common(&customer).unwrap().name.as_deref(), Some("Customer"));
    assert_eq!(net.clients[ANNA].up.len(), 1, "only the rename is sent");
    net.deliver_up(ANNA);
    net.deliver_down(ANNA); // the ack: now the undo can name the version
    assert_eq!(net.clients[ANNA].up.len(), 1);
    let undo: ClientMsg = serde_json::from_str(&net.clients[ANNA].up[0]).unwrap();
    assert!(matches!(undo, ClientMsg::Undo { of: 1, .. }), "{undo:?}");
    net.settle();
    net.assert_converged();
    assert_eq!(name(&net, &customer).as_deref(), Some("Customer"));
}

#[test]
fn undo_of_a_delete_brings_it_back_unless_what_it_refers_to_is_gone() {
    // Anna deletes the relationship "performs" (Buyer -> Place Order) with its connection.
    let mut net = net();
    let performs = net.server.model().relationships().find(|r| r.common.name.as_deref() == Some("performs")).unwrap().common.id.clone();
    let shown = net.server.editor().indexed().shown_by(&performs).next().unwrap().to_string();
    net.exec(ANNA, Command::DeleteFromModel { ids: vec![performs.clone()] }).unwrap();
    net.settle();
    let deleted = net.xml(ANNA);
    assert_eq!(net.undo(ANNA).as_deref(), Some("Delete"));
    net.settle();
    net.assert_converged();
    let at = net.server.editor().indexed();
    assert!(at.kind(&performs).is_some() && at.kind(&shown).is_some(), "relationship and connection are back");

    // Again, but Bob deletes Place Order meanwhile: the relationship would dangle.
    net.redo(ANNA).unwrap();
    net.settle();
    assert_eq!(net.xml(ANNA), deleted);
    let process = net.element(BOB, "Place Order");
    net.exec(BOB, Command::DeleteFromModel { ids: vec![process.clone()] }).unwrap();
    net.settle();
    assert_eq!(net.undo(ANNA), None);
    let n = net.clients[ANNA].notices.last().unwrap();
    assert_eq!((n.kind, n.subject.as_deref(), n.by.as_deref()), (NoticeKind::UndoSkipped, Some("Place Order"), Some("bob")));
    assert_eq!(n.error, EditError::NotFound { id: process });
    net.settle();
    net.assert_converged();
    assert!(net.server.editor().indexed().kind(&performs).is_none());
}

#[test]
fn a_pending_undo_made_impossible_by_someone_else_is_discarded() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let figure = net.figure(ANNA, &customer);
    net.exec(ANNA, moved(&net, &figure, 400)).unwrap();
    net.settle();
    net.undo(ANNA).unwrap(); // sent, but Bob's delete reaches the server first
    net.exec(BOB, Command::DeleteFromModel { ids: vec![customer] }).unwrap();
    net.deliver_up(BOB);
    net.settle();
    net.assert_converged();
    let n = &net.clients[ANNA].notices;
    assert_eq!(n.len(), 1, "told once, when it was dropped here: {n:?}");
    assert_eq!((n[0].kind, n[0].label.as_str(), n[0].by.as_deref()), (NoticeKind::Discarded, "Move", Some("bob")));
    let history = net.clients[ANNA].sync.history(&net.clients[ANNA].ed);
    assert_eq!((history.undo, history.redo), (None, None));
}

/// Bug 143: a property command logs the whole list; an undo takes back only its own part of it.
#[test]
fn undo_of_a_property_change_keeps_what_others_did_to_the_other_properties() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let id = || customer.clone();
    let add = |key: &str, value: &str| Command::AddProperty { id: id(), index: None, key: key.into(), value: value.into() };
    let set = |index, value: &str| Command::SetPropertyValue { id: id(), index, value: value.into(), expected: None };
    let shown = |net: &Net| -> String {
        let common = net.clients[ANNA].ed.indexed().common(&customer).unwrap();
        common.properties.iter().map(|p| format!("{}={}", p.key.as_deref().unwrap_or(""), p.value.as_deref().unwrap_or(""))).collect::<Vec<_>>().join(" ")
    };
    let base = shown(&net);
    let at = net.clients[ANNA].ed.properties(&customer).unwrap().len();
    let with = |rest: &str| [base.as_str(), rest].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    net.exec(ANNA, add("Owner", "Anna")).unwrap();
    net.exec(ANNA, add("Phase", "1")).unwrap();
    net.settle();

    net.exec(ANNA, set(at, "Sales")).unwrap();
    net.settle();
    net.exec(BOB, set(at + 1, "2")).unwrap();
    net.exec(BOB, add("Note", "by Bob")).unwrap();
    net.settle();
    assert_eq!(shown(&net), with("Owner=Sales Phase=2 Note=by Bob"));

    net.undo(ANNA).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(shown(&net), with("Owner=Anna Phase=2 Note=by Bob"));
    net.redo(ANNA).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(shown(&net), with("Owner=Sales Phase=2 Note=by Bob"));

    // Bob undoes his two, then Anna everything she did.
    net.undo(BOB).unwrap();
    net.undo(BOB).unwrap();
    net.settle();
    assert_eq!(shown(&net), with("Owner=Sales Phase=1"));
    for _ in 0..3 {
        net.undo(ANNA).unwrap();
    }
    net.settle();
    net.assert_converged();
    assert_eq!(shown(&net), base);
}

/// Both at once: Bob's change is not confirmed yet when Anna undoes hers.
#[test]
fn undo_and_a_concurrent_property_change_converge() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let at = net.clients[ANNA].ed.properties(&customer).unwrap().len();
    net.exec(ANNA, Command::AddProperty { id: customer.clone(), index: None, key: "Owner".into(), value: "Anna".into() }).unwrap();
    net.settle();
    net.undo(ANNA).unwrap();
    net.exec(BOB, Command::AddProperty { id: customer.clone(), index: None, key: "Note".into(), value: "Bob".into() }).unwrap();
    net.settle();
    net.assert_converged();
    let properties = net.clients[ANNA].ed.properties(&customer).unwrap();
    assert_eq!(properties[at..].iter().map(|p| p.key.as_deref().unwrap()).collect::<Vec<_>>(), ["Note"]);
}
