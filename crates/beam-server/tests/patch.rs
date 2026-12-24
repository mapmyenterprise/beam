//! Imports and script runs on the server (story 144): a client's patch committed, stored and undone
//! over WebSocket and across a restart; viewers; the message limit, which `joined` tells the client;
//! patches no Beam would send.

mod common;

use std::time::Duration;

use archimate_core::edit::{Command, EditError, Editor, Op, Patch, TxKind};
use archimate_core::sync::{ClientMsg, ServerMsg};
use archimate_core::{from_archimate_xml, to_archimate_xml, Common, Folder, Model};
use beam_server::{Config, StoreKind};
use common::*;
use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::Message;

fn submit(tx: &str, patch: Patch) -> ClientMsg {
    ClientMsg::Submit { tx: tx.into(), base: 0, ids: Some(7), command: Box::new(Command::ApplyPatch { label: "Import CSV".into(), patch }) }
}

/// An import of `n` elements with `documentation` each.
fn import(model: &Model, n: usize, documentation: &str) -> Patch {
    let mut ed = Editor::new(model.clone(), 21);
    for i in 0..n {
        let id = ed.create_concept("BusinessActor", &format!("Imported {i}"), None).unwrap();
        ed.set_documentation(&id, documentation).unwrap();
    }
    Patch::between(model, ed.model())
}

async fn xml(addr: std::net::SocketAddr, cookie: &str, model: &str) -> String {
    let r = http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", cookie)], "").await;
    to_archimate_xml(&archimate_core::archive::load(&r.body).unwrap())
}

#[tokio::test]
async fn an_import_is_stored_undone_and_survives_a_restart() {
    let mut kinds = vec![StoreKind::File];
    if cfg!(feature = "sqlite-system") {
        kinds.push(StoreKind::Sqlite);
    }
    // With the log replayed after the restart, and with a snapshot of every version.
    for (kind, snapshot_every) in kinds.into_iter().flat_map(|k| [(k, 1), (k, 100)]) {
        let dir = std::env::temp_dir().join(format!("beam-patch-{}-{}", std::process::id(), beam_server::auth::random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let config = Config { store: kind, data_dir: dir.clone(), snapshot_every, ..config() };
        let first = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let addr = first.addr;
        let admin = login(addr, ADMIN.0, ADMIN.1).await;
        let model = upload(addr, &admin, BASIC).await;
        let anna = user(addr, &admin, "anna").await;
        grant(addr, &admin, &model, "anna", "editor").await;
        let (mut a, _, state) = joined(addr, &model, &anna, None).await;
        let (mut b, _, _) = joined(addr, &model, &admin, None).await;
        assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));
        let start = snapshot_model(&state).1;
        // The administrator is faster: Anna's import runs on a model that moved on.
        let customer = element(&start, "Customer");
        let rename = Command::Rename { id: customer.clone(), name: "Client".into() };
        send(&mut b, &ClientMsg::Submit { tx: "tx-b".into(), base: 0, ids: None, command: Box::new(rename) }).await;
        let ServerMsg::Ack { applied: rename } = recv(&mut b).await else { panic!("{kind:?}") };
        assert!(matches!(recv(&mut a).await, ServerMsg::Applied { .. }));
        let renamed = xml(addr, &admin, &model).await;
        send(&mut a, &submit("tx-a", import(&start, 3, "from a file"))).await;
        let ServerMsg::Ack { applied } = recv(&mut a).await else { panic!("{kind:?}") };
        assert_eq!((applied.version, applied.kind, applied.label.as_str(), applied.ops.len()), (2, TxKind::Replace, "Import CSV", 3));
        assert_eq!(recv(&mut b).await, ServerMsg::Applied { applied: applied.clone() });
        let imported = xml(addr, &admin, &model).await;
        assert!(imported.contains("Imported 2") && imported.contains("Client"));
        first.stop().await;
        drop((a, b));

        let server = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let addr = server.addr;
        let admin = login(addr, ADMIN.0, ADMIN.1).await;
        assert_eq!(xml(addr, &admin, &model).await, imported, "{kind:?}: after the restart");
        let anna = login(addr, "anna", "anna-password").await;
        let (mut a, _, state) = joined_after(addr, &model, &anna, &rename).await;
        assert_eq!(state, ServerMsg::Catchup { transactions: vec![applied] }, "{kind:?}");
        send(&mut a, &ClientMsg::Undo { tx: "tx-u".into(), base: 2, of: 2 }).await;
        let ServerMsg::Ack { applied: undone } = recv(&mut a).await else { panic!("{kind:?}: undo after the restart") };
        assert_eq!((undone.version, undone.kind, undone.of), (3, TxKind::Undo, Some(2)));
        assert_eq!(xml(addr, &admin, &model).await, renamed);
        send(&mut a, &ClientMsg::Redo { tx: "tx-r".into(), base: 3, of: 3 }).await;
        assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }), "{kind:?}: redo");
        assert_eq!(xml(addr, &admin, &model).await, imported);
        server.stop().await;
        std::fs::remove_dir_all(dir).ok();
    }
}

#[tokio::test]
async fn a_viewer_cannot_import_and_a_patch_no_beam_sends_is_rejected() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let vera = user(addr, &admin, "vera").await;
    grant(addr, &admin, &model, "vera", "viewer").await;
    let start = from_archimate_xml(BASIC).unwrap();
    let (mut viewer, _, _) = joined(addr, &model, &vera, None).await;
    send(&mut viewer, &submit("tx-v", import(&start, 1, ""))).await;
    assert_eq!(recv(&mut viewer).await, ServerMsg::Reject { tx: "tx-v".into(), error: EditError::Forbidden });

    let (mut owner, _, _) = joined(addr, &model, &admin, None).await;
    let root = start.common.id.clone();
    // Folders in folders in folders: must not bring the server down.
    let chain = |i: usize| {
        let common = Common { id: format!("f{i}"), ..Default::default() };
        let parent = if i == 0 { start.folders[0].common.id.clone() } else { format!("f{}", i - 1) };
        Op::InsertFolder { parent, index: None, folder: Box::new(Folder { common, ..Default::default() }) }
    };
    let hostile = [
        vec![Op::RemoveFolder { id: start.folders[0].common.id.clone() }],
        vec![Op::SetModelVersion { version: None }],
        vec![Op::SetAttr { id: root, key: "name=\"x\"><".into(), value: Some("x".into()) }],
        (0..20_000).map(chain).collect(),
    ];
    for (i, ops) in hostile.into_iter().enumerate() {
        let tx = format!("tx-{i}");
        send(&mut owner, &submit(&tx, Patch { ops, before: vec![] })).await;
        assert!(matches!(recv(&mut owner).await, ServerMsg::Reject { tx: t, error: EditError::InvalidPatch { .. } } if t == tx), "patch {i}");
    }
    assert_eq!(xml(addr, &admin, &model).await, to_archimate_xml(&start));
    server.stop().await;
}

#[tokio::test]
async fn the_message_limit_is_told_and_a_large_import_fits_into_the_default() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (mut ws, hello, state) = joined(addr, &model, &admin, None).await;
    let ServerMsg::Joined { max_message: Some(limit), .. } = hello else { panic!("{hello:?}") };
    assert_eq!(limit, 8 << 20);
    let big = submit("tx-big", import(&snapshot_model(&state).1, 3000, &"x".repeat(1000)));
    let size = serde_json::to_string(&big).unwrap().len();
    assert!((3 << 20) < size && size < limit, "{size}");
    send(&mut ws, &big).await;
    let answer = try_recv(&mut ws, Duration::from_secs(60)).await;
    assert!(matches!(&answer, Some(ServerMsg::Ack { applied }) if applied.ops.len() == 3000), "no ack");
    // Over the limit the connection is closed, as for every message.
    let _ = ws.send(Message::text("x".repeat(limit + 1))).await;
    assert!(closed(&mut ws).await);
    server.stop().await;
}
