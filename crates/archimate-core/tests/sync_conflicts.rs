//! Live collaboration: the conflict table of docs/collaboration-concept.md §3.5 as named cases, and
//! the client's mechanics (backlog 19.1). Two clients, Anna (0) and Bob (1), and the server; a test
//! decides which message arrives when.

mod sync_net;

use archimate_core::edit::{BoundsChange, Command, EditError, Editor, NestMove, TxKind};
use archimate_core::rules::Violation;
use archimate_core::sync::{Authority, ClientMsg, NoticeKind, ServerMsg, SyncStatus};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Property};
use sync_net::{Net, BASIC};

const ANNA: usize = 0;
const BOB: usize = 1;

fn net() -> Net {
    Net::new(BASIC, &["anna", "bob"])
}

/// Move `figure` to (`x`, `y`), keeping the size it has on the server.
fn move_to(net: &Net, figure: &str, x: i32, y: i32) -> Command {
    let b = bounds(net.server.editor(), figure);
    Command::SetBounds { changes: vec![BoundsChange { id: figure.into(), x, y, width: b.width, height: b.height }] }
}

fn bounds(ed: &Editor, figure: &str) -> Bounds {
    ed.indexed().object(figure).unwrap().1.bounds.unwrap()
}

fn name(ed: &Editor, id: &str) -> Option<String> {
    ed.indexed().common(id).and_then(|c| c.name.clone())
}

// ── concept §3.5, row by row ──

#[test]
fn two_people_move_the_same_object_and_the_last_write_wins() {
    let mut net = net();
    let figure = net.figure(ANNA, &net.element(ANNA, "Customer"));
    net.exec(ANNA, move_to(&net, &figure, 100, 100)).unwrap();
    net.exec(BOB, move_to(&net, &figure, 300, 300)).unwrap();
    net.deliver_up(ANNA);
    net.deliver_up(BOB);
    net.settle();
    net.assert_converged();
    assert_eq!((bounds(net.server.editor(), &figure).x, bounds(net.server.editor(), &figure).y), (300, 300));
    assert!(net.clients.iter().all(|c| c.notices.is_empty()), "both moves are kept, nobody is told anything");
}

#[test]
fn two_people_rename_or_document_the_same_object_and_the_last_write_wins() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, Command::Rename { id: customer.clone(), name: "Client".into() }).unwrap();
    net.exec(BOB, Command::Rename { id: customer.clone(), name: "Buyer".into() }).unwrap();
    net.exec(BOB, Command::SetDocumentation { id: customer.clone(), text: "Bob's".into() }).unwrap();
    net.exec(ANNA, Command::SetDocumentation { id: customer.clone(), text: "Anna's".into() }).unwrap();
    // The server sees Bob's two edits first, then Anna's two.
    net.deliver_up(BOB);
    net.deliver_up(BOB);
    net.deliver_up(ANNA);
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    let at = net.server.editor().indexed();
    assert_eq!(at.common(&customer).unwrap().name.as_deref(), Some("Client"));
    assert_eq!(at.common(&customer).unwrap().documentation.as_deref(), Some("Anna's"));
}

#[test]
fn a_property_entry_changed_meanwhile_is_refused_and_the_current_value_stays() {
    let mut net = net();
    let shop = net.element(ANNA, "Shop App");
    let seen = Property { key: Some("owner".into()), value: Some("Team A".into()) };
    let set = |value: &str| Command::SetPropertyValue { id: shop.clone(), index: 0, value: value.into(), expected: Some(seen.clone()) };
    net.exec(ANNA, set("Team B")).unwrap();
    net.exec(BOB, set("Team C")).unwrap();
    net.deliver_up(ANNA);
    net.deliver_up(BOB);
    net.settle();
    net.assert_converged();
    assert_eq!(net.server.editor().properties(&shop).unwrap()[0].value.as_deref(), Some("Team B"));
    let n = &net.clients[BOB].notices;
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].kind, n[0].label.as_str()), (NoticeKind::Discarded, "Set Property Value"));
    assert_eq!(n[0].error, EditError::Changed { id: shop });
    assert_eq!(n[0].subject.as_deref(), Some("Shop App"));
}

#[test]
fn an_edit_of_something_deleted_meanwhile_is_discarded_with_who_deleted_it() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let figure = net.figure(ANNA, &customer);
    net.exec(ANNA, Command::DeleteFromModel { ids: vec![customer.clone()] }).unwrap();
    net.exec(BOB, Command::Rename { id: customer.clone(), name: "Client".into() }).unwrap();
    net.exec(BOB, move_to(&net, &figure, 500, 500)).unwrap();
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    assert!(net.server.editor().indexed().kind(&customer).is_none());
    let n = &net.clients[BOB].notices;
    assert_eq!(n.len(), 2, "one notice per discarded edit, none for the server's refusal later: {n:?}");
    assert_eq!(
        (n[0].kind, n[0].label.as_str(), n[0].subject.as_deref(), n[0].by.as_deref()),
        (NoticeKind::Discarded, "Rename", Some("Customer"), Some("anna"))
    );
    assert_eq!(n[0].error, EditError::NotFound { id: customer });
    // "Your move of 'Customer' was discarded: deleted by Anna": the figure is named after its element.
    assert_eq!((n[1].label.as_str(), n[1].subject.as_deref(), n[1].by.as_deref()), ("Move", Some("Customer"), Some("anna")));
    assert_eq!(n[1].error, EditError::NotFound { id: figure });
}

#[test]
fn a_connection_to_something_deleted_meanwhile_is_refused() {
    let mut net = net();
    let (process, order) = (net.element(ANNA, "Place Order"), net.element(ANNA, "Order"));
    let (from, to) = (net.figure(ANNA, &process), net.figure(ANNA, &order));
    net.exec(ANNA, Command::DeleteFromModel { ids: vec![order.clone()] }).unwrap();
    let view = net.view();
    net.exec(BOB, Command::CreateConnection { view, source: from, target: to.clone(), kind: "AccessRelationship".into() }).unwrap();
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    let n = &net.clients[BOB].notices;
    assert_eq!((n.len(), n[0].kind, n[0].by.as_deref()), (1, NoticeKind::Discarded, Some("anna")));
    assert_eq!(n[0].error, EditError::NotFound { id: to });
}

#[test]
fn a_delete_after_a_connection_takes_the_new_relationship_with_it() {
    let mut net = net();
    let (role, order) = (net.element(ANNA, "Buyer"), net.element(ANNA, "Order"));
    let (from, to) = (net.figure(ANNA, &role), net.figure(ANNA, &order));
    let view = net.view();
    let created = net.exec(BOB, Command::CreateConnection { view, source: from, target: to, kind: "AssociationRelationship".into() }).unwrap();
    // Anna deletes Order before she has seen Bob's connection; Bob's reaches the server first.
    net.exec(ANNA, Command::DeleteFromModel { ids: vec![order.clone()] }).unwrap();
    net.deliver_up(BOB);
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    let archimate_core::edit::Outcome::Created(created) = created else { panic!() };
    let at = net.server.editor().indexed();
    assert!(at.kind(&order).is_none());
    assert!(at.kind(created.concept.as_deref().unwrap()).is_none(), "the delete is recomputed on the server and takes Bob's new relationship");
    assert!(at.kind(&created.diagram).is_none());
    assert!(net.clients.iter().all(|c| c.notices.is_empty()));
}

#[test]
fn nesting_into_a_container_deleted_meanwhile_is_refused() {
    let mut net = net();
    let (node, customer) = (net.element(ANNA, "App Server"), net.element(ANNA, "Customer"));
    let (container, figure) = (net.figure(ANNA, &node), net.figure(ANNA, &customer));
    net.exec(ANNA, Command::DeleteFromModel { ids: vec![node] }).unwrap();
    net.exec(BOB, Command::Nest { parent: container.clone(), moves: vec![NestMove { id: figure.clone(), x: 10, y: 10 }], relations: vec![] }).unwrap();
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    assert_eq!(net.server.editor().indexed().parent(&figure), Some(net.view().as_str()), "the figure stays where it was");
    let n = &net.clients[BOB].notices;
    assert_eq!((n.len(), n[0].kind, n[0].label.as_str()), (1, NoticeKind::Discarded, "Move"));
    assert!(matches!(&n[0].error, EditError::InvalidParent { id } | EditError::NotFound { id } if *id == container), "{:?}", n[0].error);
}

#[test]
fn nesting_into_a_container_moved_meanwhile_keeps_both() {
    let mut net = net();
    let (node, customer) = (net.element(ANNA, "App Server"), net.element(ANNA, "Customer"));
    let (container, figure) = (net.figure(ANNA, &node), net.figure(ANNA, &customer));
    net.exec(ANNA, move_to(&net, &container, 600, 600)).unwrap();
    net.exec(BOB, Command::Nest { parent: container.clone(), moves: vec![NestMove { id: figure.clone(), x: 10, y: 120 }], relations: vec![] }).unwrap();
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    let ed = net.server.editor();
    assert_eq!(ed.indexed().parent(&figure), Some(container.as_str()));
    assert_eq!((bounds(ed, &figure).x, bounds(ed, &figure).y), (10, 120), "relative to the container, so it moved with it");
    assert_eq!((bounds(ed, &container).x, bounds(ed, &container).y), (600, 600));
    assert!(net.clients.iter().all(|c| c.notices.is_empty()));
}

#[test]
fn junction_rules_are_checked_against_the_current_model() {
    let mut net = net();
    let junction = net.exec(ANNA, Command::CreateConcept { kind: "Junction".into(), name: String::new(), folder: None }).unwrap();
    let archimate_core::edit::Outcome::Id(junction) = junction else { panic!() };
    net.settle();
    let process = net.element(ANNA, "Place Order");
    let relate =
        |kind: &str| Command::CreateRelationship { kind: kind.into(), name: String::new(), source: process.clone(), target: junction.clone(), folder: None };
    // Each is valid alone; together they mix types on the junction.
    net.exec(ANNA, relate("TriggeringRelationship")).unwrap();
    net.exec(BOB, relate("FlowRelationship")).unwrap();
    net.deliver_up(ANNA);
    net.settle();
    net.assert_converged();
    let n = &net.clients[BOB].notices;
    assert_eq!((n.len(), n[0].kind), (1, NoticeKind::Discarded));
    assert!(matches!(&n[0].error, EditError::NotAllowed { violation: Violation::JunctionMixedTypes { .. } }), "{:?}", n[0].error);
}

#[test]
fn an_id_that_exists_already_is_refused_not_inserted_twice() {
    let mut a = Authority::new(from_archimate_xml(BASIC).unwrap(), 0, 1);
    let create = || Command::CreateConcept { kind: "BusinessActor".into(), name: "Twin".into(), folder: None };
    a.submit_with_ids("anna", "tx-1", create(), Some(12_345)).unwrap();
    let before = to_archimate_xml(a.model());
    // Another transaction with the same id stream (a collision, or a client gone wrong).
    let err = a.submit_with_ids("bob", "tx-2", create(), Some(12_345)).unwrap_err();
    assert!(matches!(err, EditError::DuplicateId { .. }), "{err:?}");
    assert_eq!(to_archimate_xml(a.model()), before);
    assert!(a.editor().index_mismatches().is_empty());
}

// ── the client's mechanics ──

#[test]
fn a_pending_edit_keeps_its_ids_through_a_rebase() {
    let mut net = net();
    let view = net.view();
    let created = net
        .exec(BOB, Command::CreateElement { parent: view, kind: "BusinessActor".into(), name: "Supplier".into(), x: 40, y: 600, size: None, relation: None })
        .unwrap();
    let archimate_core::edit::Outcome::Created(created) = created else { panic!() };
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, Command::Rename { id: customer, name: "Client".into() }).unwrap();
    net.deliver_up(ANNA); // Anna's rename is committed first …
    net.deliver_down(BOB); // … and reaches Bob while his create is pending: rebase.
    assert!(net.clients[BOB].ed.indexed().kind(created.concept.as_deref().unwrap()).is_some(), "the shown ids stay");
    net.settle();
    net.assert_converged();
    let at = net.server.editor().indexed();
    assert_eq!(at.common(created.concept.as_deref().unwrap()).unwrap().name.as_deref(), Some("Supplier"));
    assert!(at.kind(&created.diagram).is_some(), "the server made the same ids");
    assert_eq!(net.clients[BOB].sync.replaced_acks(), 0);
}

#[test]
fn a_change_from_someone_else_comes_as_one_change_event() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let view = net.view();
    net.exec(BOB, Command::CreateView { name: "Bob's".into(), folder: None }).unwrap();
    net.exec(ANNA, Command::Rename { id: customer.clone(), name: "Client".into() }).unwrap();
    net.deliver_up(ANNA);
    let before = net.clients[BOB].changes.len();
    net.deliver_down(BOB);
    let changes = &net.clients[BOB].changes[before..];
    assert_eq!(changes.len(), 1);
    let c = &changes[0];
    assert_eq!((c.seq, c.kind, c.label.as_str()), (net.clients[BOB].ed.version(), TxKind::Do, "Rename"));
    assert!(c.touched.contains(&customer), "{c:?}");
    let views_folder = net.server.editor().indexed().parent(&view).unwrap().to_string();
    assert!(c.touched.contains(&views_folder), "Bob's pending view was rolled back and run again: {c:?}");
}

#[test]
fn after_a_reconnect_nothing_is_applied_twice() {
    for snapshot in [false, true] {
        let mut net = net();
        let shop = net.element(BOB, "Shop App");
        net.exec(BOB, Command::AddProperty { id: shop.clone(), index: None, key: "tier".into(), value: "gold".into() }).unwrap();
        // The server commits it, but the connection breaks before the ack arrives.
        net.disconnect(BOB, true);
        assert_eq!(net.clients[BOB].sync.state().status, SyncStatus::Offline);
        net.exec(BOB, Command::Rename { id: shop.clone(), name: "Shop".into() }).unwrap();
        assert_eq!(net.clients[BOB].sync.state().pending, 2);
        net.clients[BOB].snapshot_on_join = snapshot;
        net.connect(BOB);
        net.settle();
        net.assert_converged();
        let props = net.server.editor().properties(&shop).unwrap();
        assert_eq!(props.iter().filter(|p| p.key.as_deref() == Some("tier")).count(), 1, "snapshot: {snapshot}");
        assert_eq!(name(net.server.editor(), &shop).as_deref(), Some("Shop"));
        assert_eq!(net.clients[BOB].reloads, usize::from(snapshot));
        assert!(net.clients[BOB].notices.is_empty(), "{:?}", net.clients[BOB].notices);
    }
}

#[test]
fn a_script_run_is_shared() {
    let mut net = net();
    let xml = to_archimate_xml(net.clients[ANNA].ed.model()).replacen("name=\"Fixture Basic\"", "name=\"Scripted\"", 1);
    net.local(ANNA, |ed| ed.replace_with("Script", from_archimate_xml(&xml).unwrap()));
    assert_eq!(net.clients[ANNA].up.len(), 1);
    net.settle();
    net.assert_converged();
    assert_eq!(net.server.model().common.name.as_deref(), Some("Scripted"));
    assert!(net.clients[ANNA].notices.is_empty());
}

#[test]
fn a_change_too_large_for_the_server_is_taken_back() {
    let mut net = net();
    net.max_message = Some(2000);
    net.disconnect(ANNA, true);
    net.settle();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, Command::SetDocumentation { id: customer, text: "x".repeat(2000) }).unwrap();
    assert!(net.clients[ANNA].up.is_empty(), "nothing is sent");
    let n = &net.clients[ANNA].notices;
    assert_eq!((n.len(), n[0].kind, n[0].label.as_str()), (1, NoticeKind::Rejected, "Documentation"));
    assert!(matches!(n[0].error, EditError::TooLarge { limit: 2000, .. }));
    assert_eq!(net.clients[ANNA].changes.last().unwrap().kind, TxKind::Undo, "the UI hears that it was taken back");
    net.settle();
    net.assert_converged();
}

#[test]
fn the_status_follows_the_connection_and_the_pending_changes() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    let state = |net: &Net| net.clients[ANNA].sync.state();
    assert_eq!(state(&net).status, SyncStatus::Synced);
    net.exec(ANNA, Command::Rename { id: customer.clone(), name: "A".into() }).unwrap();
    assert_eq!((state(&net).status, state(&net).pending), (SyncStatus::Syncing, 1));
    net.disconnect(ANNA, false);
    net.exec(ANNA, Command::Rename { id: customer.clone(), name: "B".into() }).unwrap();
    assert_eq!((state(&net).status, state(&net).pending), (SyncStatus::Offline, 2));
    net.connect(ANNA);
    assert_eq!(state(&net).status, SyncStatus::Joining);
    let join: ClientMsg = serde_json::from_str(net.clients[ANNA].up.front().unwrap()).unwrap();
    assert!(matches!(join, ClientMsg::Join { version: Some(0), .. }), "{join:?}");
    net.settle();
    assert_eq!((state(&net).status, state(&net).pending, state(&net).version), (SyncStatus::Synced, 0, 2));
    net.assert_converged();
}

#[test]
fn a_refused_change_is_rolled_back_and_the_reason_reported() {
    // The server refuses what the client could do (here: a viewer, refused by the server only).
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, Command::Rename { id: customer.clone(), name: "Client".into() }).unwrap();
    net.exec(ANNA, Command::SetDocumentation { id: customer.clone(), text: "Docs".into() }).unwrap();
    let first = net.clients[ANNA].up.pop_front().unwrap();
    let ClientMsg::Submit { tx, .. } = serde_json::from_str(&first).unwrap() else { panic!() };
    let reject = ServerMsg::Reject { tx, error: EditError::NotRenamable { id: customer.clone() } };
    net.clients[ANNA].down.push_back(serde_json::to_string(&reject).unwrap());
    net.deliver_down(ANNA);
    assert_eq!(name(&net.clients[ANNA].ed, &customer).as_deref(), Some("Customer"), "rolled back");
    let doc = net.clients[ANNA].ed.indexed().common(&customer).unwrap().documentation.clone();
    assert_eq!(doc.as_deref(), Some("Docs"), "the later change stays");
    let n = &net.clients[ANNA].notices;
    assert_eq!((n.len(), n[0].kind, n[0].label.as_str(), n[0].subject.as_deref()), (1, NoticeKind::Rejected, "Rename", Some("Customer")));
    net.settle();
    net.assert_converged();
}
