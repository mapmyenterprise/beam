//! Live collaboration (backlog 19): the wire format of the protocol and the server's side of it
//! without network (`sync::Authority`).

use archimate_core::edit::{Command, EditError, Editor};
use archimate_core::sync::{Applied, Authority, ClientMsg, Presence, ServerMsg, PROTOCOL};
use archimate_core::{from_archimate_xml, to_archimate_xml};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn authority() -> Authority {
    Authority::new(from_archimate_xml(BASIC).unwrap(), 0, 11)
}

fn element(a: &Authority, name: &str) -> String {
    a.model().elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn rename(id: &str, name: &str) -> Command {
    Command::Rename { id: id.into(), name: name.into() }
}

#[test]
fn transactions_are_committed_in_arrival_order_with_the_senders_id() {
    let mut a = authority();
    let customer = element(&a, "Customer");
    let first = a.submit("anna", "tx-a1", rename(&customer, "Client")).unwrap();
    let second = a.submit("bob", "tx-b1", rename(&customer, "Buyer")).unwrap();
    assert_eq!((first.version, second.version), (1, 2));
    assert_eq!((first.tx.as_str(), first.author.as_str()), ("tx-a1", "anna"));
    assert_eq!((second.tx.as_str(), second.author.as_str()), ("tx-b1", "bob"));
    assert_eq!(second.label, "Rename");
    // Last write wins per field (concept §3.5).
    assert_eq!(a.model().elements().find(|e| e.common.id == customer).unwrap().common.name.as_deref(), Some("Buyer"));
    assert_eq!(a.editor().log()[1].id, "tx-b1");
}

#[test]
fn a_resent_transaction_gets_the_same_answer_and_changes_nothing() {
    let mut a = authority();
    let customer = element(&a, "Customer");
    let first = a.submit("anna", "tx-a1", rename(&customer, "Client")).unwrap();
    let again = a.submit("anna", "tx-a1", rename(&customer, "Client")).unwrap();
    assert_eq!(first, again);
    assert_eq!(a.version(), 1);
}

#[test]
fn a_command_on_something_deleted_meanwhile_is_rejected_and_the_model_unchanged() {
    let mut a = authority();
    let customer = element(&a, "Customer");
    a.submit("anna", "tx-a1", Command::DeleteFromModel { ids: vec![customer.clone()] }).unwrap();
    let before = to_archimate_xml(a.model());
    let err = a.submit("bob", "tx-b1", rename(&customer, "Client")).unwrap_err();
    assert_eq!(err, EditError::NotFound { id: customer });
    assert_eq!(to_archimate_xml(a.model()), before);
    assert_eq!(a.version(), 1);
}

#[test]
fn the_server_model_equals_the_same_commands_run_by_one_editor() {
    let mut a = authority();
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 11);
    let customer = element(&a, "Customer");
    let commands = [
        rename(&customer, "Client"),
        Command::CreateConcept { kind: "BusinessRole".into(), name: "Clerk".into(), folder: None },
        Command::SetDocumentation { id: customer.clone(), text: "Buys things".into() },
    ];
    for (i, c) in commands.into_iter().enumerate() {
        a.submit("anna", &format!("tx-{i}"), c.clone()).unwrap();
        ed.execute(c).unwrap();
    }
    assert_eq!(to_archimate_xml(a.model()), to_archimate_xml(ed.model()));
}

#[test]
fn catchup_lists_what_came_after_a_version() {
    let mut a = authority();
    let customer = element(&a, "Customer");
    for (i, name) in ["A", "B", "C"].iter().enumerate() {
        a.submit("anna", &format!("tx-{i}"), rename(&customer, name)).unwrap();
    }
    let after_one: Vec<u64> = a.since(1).unwrap().iter().map(|t| t.version).collect();
    assert_eq!(after_one, [2, 3]);
    assert_eq!(a.since(3).unwrap(), Vec::<Applied>::new());
    assert!(a.since(4).is_none(), "a version from the future needs a snapshot");

    // A server that took the model over at version 40 has no log before it.
    let b = Authority::new(from_archimate_xml(BASIC).unwrap(), 40, 1);
    assert_eq!(b.version(), 40);
    assert!(b.since(39).is_none());
    assert_eq!(b.since(40).unwrap(), Vec::<Applied>::new());
}

#[test]
fn messages_travel_as_json() {
    let join: ClientMsg = serde_json::from_str(r#"{ "type": "join", "model": "m1", "protocol": 1, "version": null }"#).unwrap();
    assert_eq!(join, ClientMsg::Join { model: "m1".into(), protocol: PROTOCOL, version: None, mark: None });

    let submit: ClientMsg =
        serde_json::from_str(r#"{ "type": "submit", "tx": "tx-1", "base": 4, "command": { "type": "rename", "id": "id-1", "name": "X" } }"#).unwrap();
    assert_eq!(submit, ClientMsg::Submit { tx: "tx-1".into(), base: 4, command: Box::new(rename("id-1", "X")), ids: None });
    // `ids` (0.3.0) is optional both ways, so older messages still read.
    let with_ids = ClientMsg::Submit { tx: "tx-2".into(), base: 4, command: Box::new(rename("id-1", "X")), ids: Some(77) };
    assert_eq!(serde_json::to_value(&with_ids).unwrap()["ids"], 77);
    assert!(serde_json::to_value(&submit).unwrap().get("ids").is_none());

    let presence = ClientMsg::Presence { presence: Presence { view: Some("v1".into()), selection: vec!["d1".into()], pointer: Some((3, 4)), dragging: None } };
    let json = serde_json::to_value(&presence).unwrap();
    assert_eq!(json["presence"]["pointer"], serde_json::json!([3, 4]));
    assert_eq!(serde_json::from_value::<ClientMsg>(json).unwrap(), presence);

    // A refusal carries the same error the UI already explains.
    let mut a = authority();
    let err = a.submit("bob", "tx-x", rename("id-gone", "X")).unwrap_err();
    let reject = ServerMsg::Reject { tx: "tx-x".into(), error: err };
    let json = serde_json::to_value(&reject).unwrap();
    assert_eq!(json, serde_json::json!({ "type": "reject", "tx": "tx-x", "error": { "error": "not-found", "id": "id-gone" } }));
    assert_eq!(serde_json::from_value::<ServerMsg>(json).unwrap(), reject);

    let customer = element(&a, "Customer");
    let applied = a.submit("anna", "tx-a", rename(&customer, "Client")).unwrap();
    let ack = ServerMsg::Ack { applied };
    let back: ServerMsg = serde_json::from_str(&serde_json::to_string(&ack).unwrap()).unwrap();
    assert_eq!(back, ack);
}
