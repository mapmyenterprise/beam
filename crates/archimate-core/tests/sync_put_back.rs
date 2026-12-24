//! The server's database is put back to an earlier state while people have a model open (story 171):
//! `beam-server restore`, Litestream or a copied file. Versions are given a second time then, so a
//! client's version alone does not say which history it has.

mod sync_net;

use archimate_core::edit::{Command, EditError, TxKind};
use archimate_core::sync::{ClientMsg, NoticeKind, ServerMsg};
use sync_net::{Net, BASIC};

fn rename(id: &str, name: &str) -> Command {
    Command::Rename { id: id.into(), name: name.into() }
}

fn new_clerk() -> Command {
    Command::CreateConcept { kind: "BusinessActor".into(), name: "Clerk".into(), folder: None }
}

/// Anna and Bob at version 5: Anna named the Customer c1, c2, c3, then Bob the Order o4, o5.
fn net() -> (Net, String, String) {
    let mut net = Net::new(BASIC, &["anna", "bob"]);
    let (customer, order) = (net.element(0, "Customer"), net.element(0, "Order"));
    for n in 1..=5 {
        let (c, id, name) = if n <= 3 { (0, &customer, format!("c{n}")) } else { (1, &order, format!("o{n}")) };
        net.exec(c, rename(id, &name)).unwrap();
        net.settle();
    }
    net.assert_converged();
    (net, customer, order)
}

/// Bob is back first and makes `n` changes, none of them to the Customer or the Order.
fn bob_goes_on(net: &mut Net, n: usize) {
    let buyer = net.element(1, "Buyer");
    net.connect(1);
    net.sync(1);
    for i in 0..n {
        net.exec(1, Command::SetDocumentation { id: buyer.clone(), text: format!("new {i}") }).unwrap();
        net.sync(1);
    }
}

#[test]
fn a_tab_that_was_ahead_gets_the_restored_model_once_others_have_passed_it() {
    // Bob is behind Anna's version, at it, and past it when she comes back.
    for (more, version) in [(1, 3), (3, 5), (5, 7)] {
        let (mut net, customer, _) = net();
        net.put_back(2);
        bob_goes_on(&mut net, more);
        assert_eq!(net.server.version(), version);
        net.settle();
        net.assert_converged();
        assert_eq!(net.element(0, "c2"), customer);
        assert!(net.clients[0].notices.is_empty());
    }
}

/// The version of a tab that opened the model just now came with the whole model, not with a change.
#[test]
fn a_tab_that_opened_the_model_and_saw_no_change_since_is_told_apart_too() {
    let (mut net, customer, _) = net();
    net.disconnect(0, true);
    net.clients[0].snapshot_on_join = true;
    net.connect(0);
    net.sync(0);
    assert_eq!((net.clients[0].reloads, net.clients[0].ed.log().len()), (1, 0));
    // Nothing happened: it goes on without the whole model.
    net.disconnect(0, true);
    net.settle();
    assert_eq!(net.clients[0].reloads, 1);

    net.put_back(2);
    bob_goes_on(&mut net, 5);
    net.settle();
    net.assert_converged();
    assert_eq!((net.clients[0].reloads, net.element(0, "c2")), (2, customer));
}

/// Where the histories are the same up to the tab's version, it only catches up.
#[test]
fn a_tab_that_was_behind_the_restored_version_catches_up() {
    let (mut net, _, order) = net();
    net.disconnect(0, true);
    for name in ["o6", "o7"] {
        net.exec(1, rename(&order, name)).unwrap();
        net.sync(1);
    }
    net.put_back(6);
    bob_goes_on(&mut net, 3);
    net.settle();
    net.assert_converged();
    assert_eq!((net.clients[0].reloads, net.clients[1].reloads), (0, 1), "Anna was at 5, Bob at 7");
    assert_eq!(net.element(0, "o6"), order);
}

/// Changes that were waiting run again on the restored model. What does not fit there is told: an
/// undo and a redo of a change that is gone, a change of something that is gone.
#[test]
fn unconfirmed_changes_go_on_the_restored_model_or_are_told() {
    let (mut net, customer, order) = net();
    net.exec(0, new_clerk()).unwrap();
    net.settle();
    let clerk = net.element(0, "Clerk");
    net.put_back(2);
    bob_goes_on(&mut net, 6);
    net.undo(0).unwrap();
    net.redo(0).unwrap();
    net.exec(0, rename(&order, "Purchase")).unwrap();
    net.exec(0, rename(&clerk, "Clerk 2")).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!((net.element(0, "c2"), net.element(0, "Purchase")), (customer, order));
    let told: Vec<_> = net.clients[0].notices.iter().map(|n| (n.kind, n.label.as_str(), &n.error)).collect();
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(matches!(told[0], (NoticeKind::UndoSkipped, "New Business Actor", EditError::NotUndoable { .. })), "{told:?}");
    assert!(matches!(told[1], (NoticeKind::RedoSkipped, _, EditError::NotUndoable { .. })), "{told:?}");
    assert!(matches!(told[2], (NoticeKind::Rejected, "Rename", EditError::NotFound { id }) if *id == clerk), "{told:?}");
}

/// A waiting "Restore this value" is of a version that is another change now: the value is set, and
/// the history does not claim that version 3 was taken back.
#[test]
fn a_waiting_restore_from_the_history_does_not_name_a_version_of_the_other_history() {
    let (mut net, customer, _) = net();
    net.put_back(2);
    bob_goes_on(&mut net, 3);
    net.exec(0, Command::Restore { reverts: 3, command: Box::new(rename(&customer, "c2 again")) }).unwrap();
    net.settle();
    net.assert_converged();
    assert_eq!(net.element(1, "c2 again"), customer);
    let last = net.server.editor().log().last().unwrap();
    assert_eq!((last.kind, last.restores, last.label.as_str()), (TxKind::Do, None, "Rename"));
}

/// The ack was lost, and the backup has the change: it is not made twice, and it is confirmed.
#[test]
fn a_change_the_backup_has_is_confirmed_when_it_is_sent_again() {
    let (mut net, _, _) = net();
    net.exec(0, new_clerk()).unwrap();
    net.disconnect(0, true);
    assert_eq!(net.server.version(), 6);
    net.exec(1, Command::SetPurpose { text: "lost".into() }).unwrap();
    net.put_back(6);
    bob_goes_on(&mut net, 4);
    net.settle();
    net.assert_converged();
    assert_eq!(net.server.model().elements().filter(|e| e.common.name.as_deref() == Some("Clerk")).count(), 1);
    assert!(net.clients[0].notices.is_empty());
}

/// A change that was lost before its author heard of it is sent again and gets the version it had
/// before, with other changes under it: its id does not tell the two apart, the time does.
#[test]
fn the_same_change_at_the_same_version_of_another_history_has_another_mark() {
    let (mut net, _, order) = net();
    net.server.set_clock(|| 1_000);
    net.exec(1, rename(&order, "o6")).unwrap();
    net.deliver_up(1);
    net.sync(0);
    net.clients[1].down.clear();
    net.put_back(2);
    net.server.set_clock(|| 2_000);
    let buyer = net.element(0, "Buyer");
    for i in 0..3 {
        net.server.submit("carl", &format!("tx-c{i}"), rename(&buyer, &format!("b{i}"))).unwrap();
    }
    net.connect(1);
    net.sync(1);
    net.sync(1);
    let (annas, now) = (net.clients[0].ed.logged(6).unwrap(), net.server.editor().logged(6).unwrap());
    assert_eq!((&annas.id, annas.time, now.time), (&now.id, 1_000, 2_000));
    net.settle();
    net.assert_converged();
}

/// Tabs and servers up to 0.4.0 know no mark (the protocol version is the same): such a tab gets the
/// whole model from a new server, and a new tab goes on with an old server as before.
#[test]
fn a_side_without_marks_is_understood() {
    let (net, _, _) = net();
    let old: ClientMsg = serde_json::from_str(r#"{ "type": "join", "model": "m", "protocol": 1, "version": 5 }"#).unwrap();
    let ClientMsg::Join { version, mark, .. } = &old else { panic!() };
    assert!(matches!(net.server.join(*version, mark.as_deref()), ServerMsg::Snapshot { version: 5, .. }));
    assert!(matches!(net.server.join(Some(0), None), ServerMsg::Catchup { transactions } if transactions.len() == 5));
    let snapshot: ServerMsg = serde_json::from_str(r#"{ "type": "snapshot", "version": 3, "file": "" }"#).unwrap();
    assert_eq!(snapshot, ServerMsg::Snapshot { version: 3, file: String::new(), mark: None });
}
