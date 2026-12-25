//! Restore from the history (backlog 24c) in a shared model (19.1): the mark "restored in version
//! N" reaches every client, and the version a restore names is the server's, also when it was an
//! own change still pending that got another version in a rebase.

mod sync_net;

use archimate_core::edit::{Command, EditError, Field, FieldChange, TxKind};
use archimate_core::sync::{Applied, ClientMsg, NoticeKind, ServerMsg};
use sync_net::{Net, BASIC};

const ANNA: usize = 0;
const BOB: usize = 1;

fn net() -> Net {
    Net::new(BASIC, &["anna", "bob"])
}

fn rename(id: &str, name: &str) -> Command {
    Command::Rename { id: id.into(), name: name.into() }
}

/// The change of `id`'s name in version `seq`, as client `c`'s history shows it.
fn name_change(net: &Net, c: usize, id: &str, seq: u64) -> FieldChange {
    let entry = net.clients[c].ed.object_history(id).into_iter().find(|e| e.seq == seq).unwrap_or_else(|| panic!("no version {seq}"));
    entry.changes.into_iter().find(|ch| ch.field == Field::Name).expect("a name change")
}

/// What client `c` queued for the server.
fn queued(net: &Net, c: usize) -> Vec<ClientMsg> {
    net.clients[c].up.iter().map(|m| serde_json::from_str(m).unwrap()).collect()
}

/// Anna renames Customer (pending, version 1 here) and restores it (pending, version 2).
fn rename_and_restore(net: &mut Net) -> String {
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, rename(&customer, "Client")).unwrap();
    let restore = name_change(net, ANNA, &customer, 1).restore.unwrap();
    assert!(matches!(restore, Command::Restore { reverts: 1, .. }));
    net.exec(ANNA, restore).unwrap();
    customer
}

#[test]
fn a_restore_by_one_client_shows_its_mark_to_the_others() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, rename(&customer, "Client")).unwrap();
    net.settle();
    let restore = name_change(&net, BOB, &customer, 1).restore.expect("Bob can restore Anna's change");
    net.exec(BOB, restore).unwrap();
    net.settle();
    net.assert_converged();
    for c in [ANNA, BOB] {
        let history = net.clients[c].ed.object_history(&customer);
        assert_eq!((history[0].seq, history[0].author.as_str(), history[0].label.as_str()), (2, "bob", "Restore Name"));
        assert_eq!((history[0].kind, history[0].restores), (TxKind::Do, Some(1)));
        let reverted = name_change(&net, c, &customer, 1);
        assert_eq!((reverted.restored_in, reverted.restore), (Some(2), None), "restored in version 2");
    }
    // Also for a client that catches up later.
    let ServerMsg::Catchup { transactions } = net.server.join(Some(0), None) else { panic!() };
    assert_eq!(transactions.iter().map(|a| a.restores).collect::<Vec<_>>(), [None, Some(1)]);
    // Undoing the restore is not a restore.
    assert_eq!(net.undo(BOB).as_deref(), Some("Restore Name"));
    net.settle();
    net.assert_converged();
    assert_eq!(net.clients[ANNA].ed.object_history(&customer)[0].restores, None);
}

#[test]
fn restores_is_optional_on_the_wire() {
    let old = r#"{"version":1,"tx":"tx-1","author":"anna","time":0,"label":"Rename","ops":[]}"#;
    let applied: Applied = serde_json::from_str(old).unwrap();
    assert_eq!(applied.restores, None);
    assert_eq!(serde_json::to_string(&applied).unwrap(), old);
}

#[test]
fn a_restore_of_a_pending_change_names_its_version_on_the_server() {
    let mut net = net();
    let customer = rename_and_restore(&mut net);
    assert!(matches!(&queued(&net, ANNA)[..], [ClientMsg::Submit { .. }]), "the restore waits for the rename's version");
    // Bob's two changes come first: Anna's rename is version 3, not 1.
    let order = net.element(BOB, "Order");
    net.exec(BOB, rename(&order, "Purchase")).unwrap();
    net.exec(BOB, rename(&order, "Request")).unwrap();
    net.sync(BOB);
    while net.deliver_down(ANNA) {}
    assert_eq!(net.clients[ANNA].ed.log().last().unwrap().restores, Some(3), "the pending restore follows the rename");
    assert_eq!(name_change(&net, ANNA, &customer, 3).restored_in, Some(4));

    net.sync(ANNA);
    let sent = queued(&net, ANNA);
    let [ClientMsg::Submit { command, base: 3, .. }] = &sent[..] else { panic!("{sent:?}") };
    assert!(matches!(**command, Command::Restore { reverts: 3, .. }), "{command:?}");
    net.settle();
    net.assert_converged();
    for c in [ANNA, BOB] {
        assert_eq!(name_change(&net, c, &customer, 3).restored_in, Some(4));
        assert_eq!(net.clients[c].sync.replaced_acks(), 0);
    }
    let logged = net.server.editor().logged(4).unwrap();
    assert!(matches!(logged.command.as_deref(), Some(Command::Restore { reverts: 3, .. })));
    assert_eq!(logged.restores, Some(3));
}

#[test]
fn a_restore_of_a_confirmed_change_keeps_its_version_through_a_rebase() {
    let mut net = net();
    let customer = net.element(ANNA, "Customer");
    net.exec(ANNA, rename(&customer, "Client")).unwrap();
    net.settle();
    let restore = name_change(&net, ANNA, &customer, 1).restore.unwrap();
    net.exec(ANNA, restore).unwrap();
    let order = net.element(BOB, "Order");
    net.exec(BOB, rename(&order, "Purchase")).unwrap();
    net.sync(BOB);
    net.settle();
    net.assert_converged();
    assert_eq!(name_change(&net, BOB, &customer, 1).restored_in, Some(3));
}

/// The rename reaches the server, its ack is lost: the answer after the next join tells the version.
#[test]
fn a_restore_of_a_pending_change_survives_a_reconnect() {
    for snapshot in [false, true] {
        let mut net = net();
        let order = net.element(BOB, "Order");
        net.exec(BOB, rename(&order, "Purchase")).unwrap();
        net.deliver_up(BOB);
        let customer = rename_and_restore(&mut net);
        net.disconnect(ANNA, true);
        assert_eq!(net.server.version(), 2, "Bob's rename, then Anna's");
        net.clients[ANNA].snapshot_on_join = snapshot;
        net.settle();
        net.assert_converged();
        assert_eq!(net.server.version(), 3, "snapshot: {snapshot}");
        assert_eq!(net.server.editor().logged(3).unwrap().restores, Some(2), "snapshot: {snapshot}");
        assert_eq!(name_change(&net, BOB, &customer, 2).restored_in, Some(3));
        assert!(net.clients[ANNA].notices.is_empty(), "{:?}", net.clients[ANNA].notices);
    }
}

/// The server refuses the change the restore names: there is nothing to restore.
#[test]
fn a_restore_of_a_refused_change_is_discarded() {
    let mut net = net();
    let customer = rename_and_restore(&mut net);
    let sent = queued(&net, ANNA);
    let ClientMsg::Submit { tx, .. } = &sent[0] else { panic!() };
    net.clients[ANNA].up.clear();
    let reject = ServerMsg::Reject { tx: tx.clone(), error: EditError::NotFound { id: customer } };
    net.clients[ANNA].down.push_back(serde_json::to_string(&reject).unwrap());
    net.settle();
    net.assert_converged();
    assert_eq!(net.server.version(), 0);
    let notices = &net.clients[ANNA].notices;
    let kinds: Vec<_> = notices.iter().map(|n| (n.kind, n.label.as_str())).collect();
    assert_eq!(kinds, [(NoticeKind::Discarded, "Restore Name"), (NoticeKind::Rejected, "Rename")]);
    assert!(matches!(notices[0].error, EditError::InvalidRestore { .. }));
}
