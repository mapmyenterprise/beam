//! A collaboration server restarted from storage (backlog 19.4): `Authority::restore` from a
//! snapshot and the stored transactions gives the same model, the same log and the same answers.

use archimate_core::edit::Command;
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
