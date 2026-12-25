//! Sync over WebSocket (backlog 19.2; concept §3.2): two (or three) real WebSocket clients on one
//! model.

mod common;

use std::time::Duration;

use archimate_core::edit::{Command, EditError};
use archimate_core::sync::{ClientMsg, Presence, ServerMsg};
use beam_server::Config;
use common::*;
use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::Message;

/// A server, a shared model and two editors, anna and bob.
async fn team(config: Config) -> (beam_server::Running, String, String, String, String) {
    let (server, _) = start_with(config).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let anna = user(addr, &admin, "anna").await;
    let bob = user(addr, &admin, "bob").await;
    grant(addr, &admin, &model, "anna", "editor").await;
    grant(addr, &admin, &model, "bob", "editor").await;
    (server, model, admin, anna, bob)
}

fn submit(tx: &str, command: Command) -> ClientMsg {
    ClientMsg::Submit { tx: tx.into(), base: 0, ids: None, command: Box::new(command) }
}

fn session(joined: &ServerMsg) -> String {
    match joined {
        ServerMsg::Joined { you, .. } => you.session.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn two_clients_see_each_others_changes() {
    let (server, model, _, anna, bob) = team(config()).await;
    let addr = server.addr;
    let (mut a, a_joined, state) = joined(addr, &model, &anna, None).await;
    let (version, m) = snapshot_model(&state);
    assert_eq!(version, 0);
    match &a_joined {
        ServerMsg::Joined { you, peers, .. } => {
            assert_eq!((you.name.as_str(), you.role), ("ANNA", archimate_core::sync::Role::Editor));
            assert!(you.color.starts_with('#'));
            assert!(peers.is_empty());
        }
        other => panic!("{other:?}"),
    }
    let (mut b, b_joined, _) = joined(addr, &model, &bob, None).await;
    match &b_joined {
        ServerMsg::Joined { peers, .. } => assert_eq!(peers.iter().map(|p| p.peer.name.as_str()).collect::<Vec<_>>(), ["ANNA"]),
        other => panic!("{other:?}"),
    }
    match recv(&mut a).await {
        ServerMsg::PeerJoined { peer } => assert_eq!((peer.name.as_str(), peer.session), ("BOB", session(&b_joined))),
        other => panic!("{other:?}"),
    }

    // Anna renames: ack to her, applied to Bob, the same transaction.
    let customer = element(&m, "Customer");
    send(&mut a, &submit("tx-a1", Command::Rename { id: customer.clone(), name: "Client".into() })).await;
    let ServerMsg::Ack { applied: acked } = recv(&mut a).await else { panic!() };
    let ServerMsg::Applied { applied } = recv(&mut b).await else { panic!() };
    assert_eq!(acked, applied);
    assert_eq!((applied.version, applied.tx.as_str(), applied.label.as_str()), (1, "tx-a1", "Rename"));
    assert!(applied.author.starts_with("u-"), "pseudonymous author id: {}", applied.author);
    assert!(!applied.ops.is_empty());

    // Bob creates a role: the other way round.
    send(&mut b, &submit("tx-b1", Command::CreateConcept { kind: "BusinessRole".into(), name: "Clerk".into(), folder: None })).await;
    let ServerMsg::Ack { applied: acked } = recv(&mut b).await else { panic!() };
    let ServerMsg::Applied { applied } = recv(&mut a).await else { panic!() };
    assert_eq!(acked, applied);
    assert_eq!(applied.version, 2);

    // A command on something deleted meanwhile is rejected, only to its sender.
    send(&mut a, &submit("tx-a2", Command::DeleteFromModel { ids: vec![customer.clone()] })).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }));
    assert!(matches!(recv(&mut b).await, ServerMsg::Applied { .. }));
    send(&mut b, &submit("tx-b2", Command::Rename { id: customer.clone(), name: "Buyer".into() })).await;
    assert_eq!(recv(&mut b).await, ServerMsg::Reject { tx: "tx-b2".into(), error: EditError::NotFound { id: customer.clone() } });
    assert_eq!(try_recv(&mut a, Duration::from_millis(200)).await, None);

    // Bob leaves; Anna hears it.
    b.close(None).await.unwrap();
    assert_eq!(recv(&mut a).await, ServerMsg::PeerLeft { session: session(&b_joined) });
    server.stop().await;
}

#[tokio::test]
async fn presence_is_relayed_merged_to_ten_per_second_and_shown_to_newcomers() {
    let (server, model, admin, anna, bob) = team(config()).await;
    let addr = server.addr;
    let (mut a, a_joined, _) = joined(addr, &model, &anna, None).await;
    let (mut b, _, _) = joined(addr, &model, &bob, None).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));
    for x in 0..20 {
        send(&mut a, &ClientMsg::Presence { presence: Presence { view: Some("id-view".into()), selection: vec![], pointer: Some((x, 5)), dragging: None } })
            .await;
    }
    let mut seen = Vec::new();
    while let Some(msg) = try_recv(&mut b, Duration::from_millis(600)).await {
        match msg {
            ServerMsg::Presence { session: s, presence } => {
                assert_eq!(s, session(&a_joined));
                seen.push(presence.pointer.unwrap().0);
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(seen.len() <= 4, "at most about ten per second: {seen:?}");
    assert_eq!(seen.last(), Some(&19), "the latest presence arrives: {seen:?}");
    // The sender does not get its own presence back.
    assert_eq!(try_recv(&mut a, Duration::from_millis(100)).await, None);
    // Someone joining later sees Anna's presence in `joined`.
    let (_c, c_joined, _) = joined(addr, &model, &admin, None).await;
    match c_joined {
        ServerMsg::Joined { peers, .. } => {
            let anna = peers.iter().find(|p| p.peer.name == "ANNA").unwrap();
            assert_eq!(anna.presence.pointer, Some((19, 5)));
        }
        other => panic!("{other:?}"),
    }
    server.stop().await;
}

#[tokio::test]
async fn a_reconnect_catches_up_and_a_resend_gets_the_same_answer() {
    let (server, model, _, anna, bob) = team(config()).await;
    let addr = server.addr;
    let (mut a, _, state) = joined(addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(&mut a, &submit("tx-a1", Command::Rename { id: customer.clone(), name: "Client".into() })).await;
    let ServerMsg::Ack { applied: first } = recv(&mut a).await else { panic!() };
    a.close(None).await.unwrap();

    let (mut b, _, _) = joined(addr, &model, &bob, None).await;
    for (i, name) in ["B1", "B2"].iter().enumerate() {
        send(&mut b, &submit(&format!("tx-b{i}"), Command::Rename { id: customer.clone(), name: (*name).into() })).await;
        assert!(matches!(recv(&mut b).await, ServerMsg::Ack { .. }));
    }

    // Anna comes back at version 1: the two transactions she missed.
    let (mut a, _, state) = joined_after(addr, &model, &anna, &first).await;
    match state {
        ServerMsg::Catchup { transactions } => {
            assert_eq!(transactions.iter().map(|t| t.version).collect::<Vec<_>>(), [2, 3]);
            assert_eq!(transactions[1].tx, "tx-b1");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(recv(&mut b).await, ServerMsg::PeerJoined { .. }));
    // Her transaction resent after the reconnect: the same ack, nothing committed again.
    send(&mut a, &submit("tx-a1", Command::Rename { id: customer.clone(), name: "Client".into() })).await;
    assert_eq!(recv(&mut a).await, ServerMsg::Ack { applied: first });
    assert_eq!(try_recv(&mut b, Duration::from_millis(200)).await, None);
    // A client ahead of the server (or without a version) gets a snapshot.
    let (_c, _, state) = joined(addr, &model, &anna, Some(99)).await;
    assert_eq!(snapshot_model(&state).0, 3);
    // So does one that does not say which version 1 it has (a tab from before 0.5.0).
    let (_e, _, state) = joined(addr, &model, &anna, Some(1)).await;
    assert_eq!(snapshot_model(&state).0, 3);
    let (_d, _, state) = joined(addr, &model, &anna, Some(0)).await;
    assert!(matches!(state, ServerMsg::Catchup { transactions } if transactions.len() == 3));
    server.stop().await;
}

#[tokio::test]
async fn wrong_protocol_unknown_model_no_access_and_bad_messages_are_refused() {
    let (server, model, admin, anna, _) = team(config()).await;
    let addr = server.addr;
    let carl = user(addr, &admin, "carl").await;
    let o = origin(addr);
    let refused = |reason: &str| ServerMsg::Refused { reason: reason.into() };

    let mut ws = connect(addr, &model, Some(&anna), Some(&o)).await.unwrap();
    send(&mut ws, &ClientMsg::Join { model: model.clone(), protocol: 99, version: None, mark: None }).await;
    assert_eq!(recv(&mut ws).await, refused("protocol"));
    assert!(closed(&mut ws).await);

    let mut ws = connect(addr, "m-unknown", Some(&anna), Some(&o)).await.unwrap();
    send(&mut ws, &join("m-unknown", None)).await;
    assert_eq!(recv(&mut ws).await, refused("not-found"));

    let mut ws = connect(addr, &model, Some(&carl), Some(&o)).await.unwrap();
    send(&mut ws, &join(&model, None)).await;
    assert_eq!(recv(&mut ws).await, refused("no-access"));
    assert!(closed(&mut ws).await);

    // The join must name the model of the URL.
    let mut ws = connect(addr, &model, Some(&anna), Some(&o)).await.unwrap();
    send(&mut ws, &join("m-other", None)).await;
    assert_eq!(recv(&mut ws).await, refused("bad-request"));

    // Anything before the join, or unreadable JSON after it.
    let mut ws = connect(addr, &model, Some(&anna), Some(&o)).await.unwrap();
    send(&mut ws, &ClientMsg::Presence { presence: Presence::default() }).await;
    assert_eq!(recv(&mut ws).await, refused("bad-request"));
    let (mut ws, _, _) = joined(addr, &model, &anna, None).await;
    ws.send(Message::text("{\"type\":\"launch\"}")).await.unwrap();
    assert_eq!(recv(&mut ws).await, refused("bad-request"));
    assert!(closed(&mut ws).await);
    server.stop().await;
}

#[tokio::test]
async fn messages_over_the_size_limit_close_the_connection() {
    let (server, model, _, anna, _) = team(Config { max_message_bytes: 64 * 1024, ..config() }).await;
    let (mut a, _, _) = joined(server.addr, &model, &anna, None).await;
    let big = format!("{{\"type\":\"presence\",\"presence\":{{\"selection\":[\"{}\"]}}}}", "x".repeat(100 * 1024));
    let _ = a.send(Message::text(big)).await;
    assert!(closed(&mut a).await);
    server.stop().await;
}

/// A model that has grown to the limit takes only what makes it smaller; a resent change that was
/// committed still gets its ack.
#[tokio::test]
async fn a_model_at_its_size_limit_only_shrinks() {
    let size = archimate_core::archive::unpacked_size(&archimate_core::from_archimate_xml(BASIC).unwrap());
    let (server, model, _, anna, _) = team(Config { max_model_bytes: size + 5_000, ..config() }).await;
    let (mut a, _, state) = joined(server.addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    let documentation = |n: usize| Command::SetDocumentation { id: customer.clone(), text: "x".repeat(n) };
    // Changes that take each other's place do not add up.
    for i in 0..10 {
        send(&mut a, &submit(&format!("small-{i}"), documentation(4_000))).await;
        assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }));
    }
    send(&mut a, &submit("large", documentation(6_000))).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }), "one change may go over it");
    send(&mut a, &submit("more", Command::Rename { id: customer.clone(), name: "N".into() })).await;
    match recv(&mut a).await {
        ServerMsg::Reject { tx, error: EditError::ModelTooLarge { size: now, limit } } => {
            assert_eq!((tx.as_str(), limit), ("more", size + 5_000));
            assert!(now > limit && now < limit + 5_000, "{now}");
        }
        other => panic!("{other:?}"),
    }
    send(&mut a, &submit("large", documentation(6_000))).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }), "sent again");
    send(&mut a, &submit("less", Command::DeleteFromModel { ids: vec![customer.clone()] })).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }));
    send(&mut a, &submit("again", Command::CreateConcept { folder: None, kind: "Node".into(), name: "N".into() })).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }), "there is room again");
    server.stop().await;
}

#[tokio::test]
async fn a_user_has_only_so_many_connections() {
    let (server, model, _, anna, bob) = team(Config { max_connections_per_user: 2, ..config() }).await;
    let (first, ..) = joined(server.addr, &model, &anna, None).await;
    let (_second, ..) = joined(server.addr, &model, &anna, None).await;
    let mut third = connect(server.addr, &model, Some(&anna), Some(&origin(server.addr))).await.unwrap();
    assert_eq!(recv(&mut third).await, ServerMsg::Refused { reason: "too-many-connections".into() });
    assert!(closed(&mut third).await);
    let (_bobs, ..) = joined(server.addr, &model, &bob, None).await;
    // One that closes makes room.
    drop(first);
    for attempt in 0.. {
        let mut ws = connect(server.addr, &model, Some(&anna), Some(&origin(server.addr))).await.unwrap();
        send(&mut ws, &join(&model, None)).await;
        match recv(&mut ws).await {
            ServerMsg::Joined { .. } => break,
            other => assert!(attempt < 50 && other == ServerMsg::Refused { reason: "too-many-connections".into() }, "{other:?}"),
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn too_many_commands_per_second_close_the_connection() {
    let (server, model, _, anna, _) = team(Config { submits_per_second: 5, ..config() }).await;
    let (mut a, _, state) = joined(server.addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    for i in 0..10 {
        let _ = a
            .send(Message::text(serde_json::to_string(&submit(&format!("tx-{i}"), Command::Rename { id: customer.clone(), name: format!("N{i}") })).unwrap()))
            .await;
    }
    // Acks of the commands within the limit may still be on their way when the connection is
    // refused, and once it is gone the model ignores what is left of its queue: the client
    // resends unacknowledged transactions after reconnecting (concept §6), a committed one gets
    // its ack again.
    let mut acks = 0;
    loop {
        match recv(&mut a).await {
            ServerMsg::Ack { .. } => acks += 1,
            ServerMsg::Refused { reason } => {
                assert_eq!(reason, "rate-limit");
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(acks <= 5);
    assert!(closed(&mut a).await);
    let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
    let r = http(server.addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &admin)], "").await;
    let version: u64 = r.headers["x-beam-version"].to_str().unwrap().parse().unwrap();
    assert!(version <= 5, "nothing over the limit was committed: {version}");
    server.stop().await;
}

/// Per-user undo (19.6) through the server: Anna takes back and restores her own change; Bob's is not hers to undo.
#[tokio::test]
async fn undo_and_redo_take_back_only_your_own_change() {
    let (server, model, _, anna, bob) = team(config()).await;
    let (mut a, _, state) = joined(server.addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(&mut a, &submit("tx-a", Command::Rename { id: customer, name: "Client".into() })).await;
    let ServerMsg::Ack { applied: renamed } = recv(&mut a).await else { panic!() };
    let (mut b, _, _) = joined(server.addr, &model, &bob, None).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));

    send(&mut b, &ClientMsg::Undo { tx: "tx-b".into(), base: 1, of: renamed.version }).await;
    assert!(matches!(recv(&mut b).await, ServerMsg::Reject { tx, .. } if tx == "tx-b"));

    send(&mut a, &ClientMsg::Undo { tx: "tx-u".into(), base: 1, of: renamed.version }).await;
    let ServerMsg::Ack { applied: undone } = recv(&mut a).await else { panic!() };
    assert_eq!((undone.version, undone.tx.as_str()), (2, "tx-u"));
    assert_eq!(recv(&mut b).await, ServerMsg::Applied { applied: undone.clone() });

    send(&mut a, &ClientMsg::Redo { tx: "tx-r".into(), base: 2, of: undone.version }).await;
    let ServerMsg::Ack { applied: redone } = recv(&mut a).await else { panic!() };
    assert_eq!((redone.version, redone.tx.as_str()), (3, "tx-r"));
    assert_eq!(recv(&mut b).await, ServerMsg::Applied { applied: redone });
    server.stop().await;
}
