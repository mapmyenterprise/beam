//! A collaboration server restarted from storage (backlog 19.4): `Authority::restore` from a
//! snapshot and the stored transactions gives the same model, the same log and the same answers.

use archimate_core::edit::{Command, EditError};
use archimate_core::sync::Authority;
use archimate_core::{from_archimate_xml, to_archimate_xml};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn element(a: &Authority, name: &str) -> String {
    a.model().elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

/// Three transactions, a snapshot after the second (as the server stores it), then a restart.
#[test]
fn a_restored_authority_has_the_model_the_log_and_the_resend_answers() {
    let mut a = Authority::new(from_archimate_xml(BASIC).unwrap(), 0, 11);
    let customer = element(&a, "Customer");
    a.submit("anna", "tx-a1", Command::Rename { id: customer.clone(), name: "Client".into() }).unwrap();
    a.submit("bob", "tx-b1", Command::CreateConcept { kind: "BusinessRole".into(), name: "Clerk".into(), folder: None }).unwrap();
    let snapshot = (a.version(), to_archimate_xml(a.model()));
    let third = a.submit("anna", "tx-a2", Command::SetDocumentation { id: customer.clone(), text: "Buys".into() }).unwrap();

    let stored = a.editor().log().to_vec();
    let b = Authority::restore(from_archimate_xml(&snapshot.1).unwrap(), snapshot.0, &stored, 99).unwrap();
    assert_eq!(b.version(), 3);
    assert_eq!(to_archimate_xml(b.model()), to_archimate_xml(a.model()));
    // The log is the same, ids, authors, times and ops included.
    assert_eq!(b.editor().log(), a.editor().log());
    // Catchup reaches back before the snapshot.
    assert_eq!(b.since(0).unwrap().len(), 3);
    // A resend of a transaction committed before the restart gets the same answer.
    let mut b = b;
    assert_eq!(b.submit("anna", "tx-a2", Command::SetDocumentation { id: customer.clone(), text: "Buys".into() }).unwrap(), third);
    assert_eq!(b.submit("bob", "tx-b1", Command::DeleteFromModel { ids: vec![customer.clone()] }).unwrap().version, 2);
    assert_eq!(b.version(), 3);
}

#[test]
fn a_log_with_a_gap_after_the_snapshot_is_refused() {
    let mut a = Authority::new(from_archimate_xml(BASIC).unwrap(), 0, 11);
    let customer = element(&a, "Customer");
    for (i, name) in ["A", "B", "C"].iter().enumerate() {
        a.submit("anna", &format!("tx-{i}"), Command::Rename { id: customer.clone(), name: (*name).into() }).unwrap();
    }
    let mut log = a.editor().log().to_vec();
    log.remove(1);
    let err = Authority::restore(from_archimate_xml(BASIC).unwrap(), 0, &log, 1).err().unwrap();
    assert!(err.contains("continues at 3"), "{err}");
}

/// Per-user undo (19.6) and the mark of a restore from the history (24c) across a restart, with the
/// snapshot before, between and after them.
#[test]
fn undo_and_restored_marks_survive_a_restart_from_any_snapshot() {
    let mut a = Authority::new(from_archimate_xml(BASIC).unwrap(), 0, 11);
    let (customer, order) = (element(&a, "Customer"), element(&a, "Order"));
    let rename = |id: &str, name: &str| Command::Rename { id: id.into(), name: name.into() };
    let mut snapshots = vec![to_archimate_xml(a.model())];
    a.submit("anna", "tx-1", rename(&customer, "Client")).unwrap();
    snapshots.push(to_archimate_xml(a.model()));
    a.submit("bob", "tx-2", rename(&order, "Purchase")).unwrap();
    snapshots.push(to_archimate_xml(a.model()));
    // Anna's undo steps back over Bob's newer change, then her redo.
    a.undo("anna", "tx-3", 1).unwrap();
    snapshots.push(to_archimate_xml(a.model()));
    a.redo("anna", "tx-4", 3).unwrap();
    snapshots.push(to_archimate_xml(a.model()));
    a.submit("bob", "tx-5", Command::Restore { reverts: 1, command: Box::new(rename(&customer, "Customer")) }).unwrap();
    snapshots.push(to_archimate_xml(a.model()));

    let log = a.editor().log().to_vec();
    assert_eq!(log[4].restores, Some(1));
    for (version, xml) in snapshots.iter().enumerate() {
        let mut b = Authority::restore(from_archimate_xml(xml).unwrap(), version as u64, &log, 99).unwrap();
        assert_eq!(b.editor().log(), &log[..], "from version {version}");
        assert_eq!(to_archimate_xml(b.model()), to_archimate_xml(a.model()), "from version {version}");
        assert_eq!(b.since(4).unwrap()[0].restores, Some(1));
        // Bob takes back his change of before the restart; Anna's is not his.
        assert_eq!(b.undo("bob", "tx-6", 1).unwrap_err(), EditError::NotUndoable { seq: 1 });
        assert_eq!(b.undo("bob", "tx-6", 2).unwrap().version, 6);
        assert_eq!(element(&b, "Order"), order);
        assert_eq!(b.redo("bob", "tx-7", 6).unwrap().version, 7);
        assert_eq!(element(&b, "Purchase"), order);
    }
}
