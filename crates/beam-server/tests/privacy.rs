//! Privacy (story 76): what is left of a deleted user, and the file with everything about one.

mod common;

use archimate_core::edit::Command;
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::store::{AuditFilter, Store};
use common::*;
use hyper::StatusCode;
use serde_json::{json, Value};

fn rename(tx: &str, id: &str, name: &str) -> ClientMsg {
    ClientMsg::Submit { tx: tx.into(), base: 0, command: Box::new(Command::Rename { id: id.into(), name: name.into() }), ids: None }
}

/// `user` renames the Customer of `model`.
async fn change(addr: std::net::SocketAddr, model: &str, user: &str, tx: &str, name: &str) {
    let (mut ws, _, state) = joined(addr, model, user, None).await;
    let customer = snapshot_model(&state).1.elements().next().unwrap().common.id.clone();
    send(&mut ws, &rename(tx, &customer, name)).await;
    let answer = recv(&mut ws).await;
    assert!(matches!(answer, ServerMsg::Ack { .. }), "{answer:?}");
}

async fn get(addr: std::net::SocketAddr, cookie: &str, path: &str) -> Resp {
    http(addr, "GET", path, &[("cookie", cookie)], "").await
}

#[tokio::test]
async fn a_deleted_user_is_the_same_former_user_for_everyone_and_nothing_names_them() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (anna, bob, carl) = (user(addr, &admin, "anna").await, user(addr, &admin, "bob").await, user(addr, &admin, "carl").await);
    let ids = ["anna", "bob", "carl"].map(|n| store.user_by_name(n).unwrap().unwrap().id);
    for name in ["anna", "bob", "carl"] {
        grant(addr, &admin, &model, name, "owner").await;
    }
    change(addr, &model, &anna, "tx-1", "One").await;
    change(addr, &model, &bob, "tx-2", "Two").await;
    let (_, token) = make_token(addr, &anna).await;
    let (_, carls) = make_token(addr, &carl).await;
    let link = call(addr, &anna, "POST", &format!("/api/models/{model}/invites"), json!({ "role": "viewer" })).await.json();
    assert_eq!(api(addr, &token, "/models").await.status, StatusCode::OK);
    let entries = store.audit_log(&AuditFilter::default(), 1000).unwrap().len();

    // Bob first: he is #1, however the history is sorted.
    for id in [&ids[1], &ids[0]] {
        assert_eq!(call(addr, &admin, "DELETE", &format!("/api/users/{id}"), json!({})).await.status, StatusCode::NO_CONTENT);
    }
    let former = json!({ ids[0].as_str(): "Former user #2", ids[1].as_str(): "Former user #1" });
    for who in [&admin, &carl] {
        let authors = get(addr, who, &format!("/api/models/{model}/authors")).await.json();
        let named: Value = authors.as_array().unwrap().iter().map(|a| (a["id"].as_str().unwrap().to_string(), a["name"].clone())).collect();
        assert_eq!(named, former);
    }
    let changes = api(addr, &carls, &format!("/models/{model}/transactions?since=0")).await.json();
    let changes: Vec<&Value> = changes["transactions"].as_array().unwrap().iter().map(|t| &t["author"]["name"]).collect();
    assert_eq!(changes, ["Former user #2", "Former user #1"]);
    let log = get(addr, &admin, &format!("/api/audit?user={}", ids[0])).await.json();
    assert!(log["entries"].as_array().unwrap().iter().any(|e| e["actor"]["name"] == "Former user #2"));

    // History and audit log are whole, by the ids alone.
    assert_eq!(store.transactions_after(&model, 0).unwrap().iter().map(|t| &t.author).collect::<Vec<_>>(), [&ids[0], &ids[1]]);
    assert_eq!(store.audit_log(&AuditFilter::default(), 1000).unwrap().len(), entries + 2);
    // The way in is gone: account, role, token, session, and the link she made.
    assert_eq!((store.user_by_id(&ids[0]).unwrap(), store.role(&model, &ids[0]).unwrap(), store.tokens(&ids[0]).unwrap()), (None, None, vec![]));
    assert_eq!(store.invites(&model).unwrap(), vec![]);
    assert_eq!(api(addr, &token, "/models").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(get(addr, &anna, "/api/me").await.status, StatusCode::UNAUTHORIZED);
    let accept = call(addr, &carl, "POST", &format!("/api/models/{model}/invites/accept"), json!({ "token": link["token"] })).await;
    assert_eq!(accept.status, StatusCode::NOT_FOUND);
    // No answer to anyone has the name.
    for path in ["/api/users".into(), "/api/audit".into(), "/api/audit/export".into(), format!("/api/models/{model}/grants")] {
        let text = get(addr, &admin, &path).await.text().to_lowercase();
        assert!(!text.contains("anna") && !text.contains("bob"), "{path}: {text}");
    }
    server.stop().await;
}

#[tokio::test]
async fn a_user_gets_everything_about_themselves_and_nothing_else() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let bob = user(addr, &admin, "bob").await;
    let anna_id = store.user_by_name("anna").unwrap().unwrap().id;
    let admin_id = store.user_by_name("admin").unwrap().unwrap().id;
    let own = upload(addr, &anna, BASIC).await;
    let left = upload(addr, &admin, BASIC).await;
    for name in ["anna", "bob"] {
        grant(addr, &admin, &left, name, "editor").await;
    }
    change(addr, &own, &anna, "tx-1", "Hers").await;
    change(addr, &left, &bob, "tx-2", "His secret").await;
    change(addr, &left, &anna, "tx-3", "Theirs").await;
    let (token_id, token) = make_token(addr, &anna).await;
    let link = call(addr, &anna, "POST", &format!("/api/models/{own}/invites"), json!({ "role": "viewer" })).await.json();
    // She may no longer open that one.
    assert!(call(addr, &admin, "DELETE", &format!("/api/models/{left}/grants/anna"), json!({})).await.status.is_success());

    let r = get(addr, &anna, "/api/me/export").await;
    assert_eq!((r.status, r.headers["content-disposition"].to_str().unwrap()), (StatusCode::OK, "attachment; filename=\"beam-data-anna.json\""));
    let text = r.text();
    let data = r.json();
    assert_eq!((data["kind"].as_str(), data["beamFormat"].as_u64()), (Some("beam-user-data"), Some(1)));
    let account = &data["account"];
    assert_eq!((&account["id"], &account["username"], &account["name"]), (&json!(anna_id), &json!("anna"), &json!("ANNA")));
    assert!(account["lastSignIn"].as_str().unwrap().ends_with('Z'));
    let named = json!({ "id": own, "name": "Shared" });
    assert_eq!(data["roles"], json!([{ "model": named, "role": "owner" }]));
    assert_eq!(data["modelsCreated"][0]["model"], named);
    assert_eq!((&data["accessTokens"][0]["id"], &data["accessTokens"][0]["name"]), (&json!(token_id), &json!("test")));
    assert_eq!((&data["inviteLinks"][0]["id"], &data["inviteLinks"][0]["model"]), (&link["id"], &named));
    // Her changes, and only hers; of the model she cannot open any more neither name nor labels.
    let changes: Vec<&Value> = data["changes"].as_array().unwrap().iter().collect();
    assert_eq!(changes.len(), 2);
    let of = |model: &str| *changes.iter().find(|c| c["model"]["id"] == model).unwrap();
    assert_eq!((&of(&own)["model"], of(&own)["changes"].as_array().unwrap().len()), (&named, 1));
    assert!(of(&own)["changes"][0]["label"].is_string());
    let hidden = &of(&left)["changes"];
    assert_eq!((&of(&left)["model"], hidden.as_array().unwrap().len()), (&json!({ "id": left, "name": null }), 1));
    assert_eq!((&hidden[0]["version"], &hidden[0]["kind"], hidden[0].get("label")), (&json!(2), &json!("do"), None));
    // What was done to her account, without who did it.
    let log = data["auditLog"].as_array().unwrap();
    let entry = |event: &str| log.iter().find(|e| e["event"] == event).unwrap_or_else(|| panic!("{event} in {text}"));
    assert_eq!((&entry("userCreated")["byUser"], &entry("userCreated")["aboutUser"]), (&json!(false), &json!(true)));
    assert_eq!((&entry("signIn")["byUser"], &entry("signIn")["aboutUser"]), (&json!(true), &json!(false)));
    assert_eq!(data["auditLogCutOff"], json!(false));
    let bob_id = store.user_by_name("bob").unwrap().unwrap().id;
    for word in ["argon2", "hash", "secret", "Theirs", "127.0.0.1", "bob", &bob_id, &admin_id, &token, link["token"].as_str().unwrap()] {
        assert!(!text.contains(word), "{word} in {text}");
    }

    // The same for an administrator, who is asked; it says no more because of that.
    let path = format!("/api/users/{anna_id}/export");
    let theirs = get(addr, &admin, &path).await;
    assert_eq!((&theirs.json()["changes"], &theirs.json()["roles"]), (&data["changes"], &data["roles"]));
    assert_eq!(get(addr, &bob, &path).await.status, StatusCode::FORBIDDEN);
    assert_eq!(get(addr, &admin, "/api/users/u-none/export").await.status, StatusCode::NOT_FOUND);
    for path in ["/api/me/export", &path] {
        assert_eq!(get(addr, "", path).await.status, StatusCode::UNAUTHORIZED);
    }
    // An access token is no way to it.
    let with_token = http(addr, "GET", "/api/me/export", &[("authorization", &format!("Bearer {token}"))], "").await;
    assert_eq!(with_token.status, StatusCode::UNAUTHORIZED);
    // Both are in the audit log, the refused ones are not.
    let log = get(addr, &admin, "/api/audit?event=userDataExported").await.json();
    let who: Vec<_> = log["entries"].as_array().unwrap().iter().map(|e| (e["actor"]["name"].as_str().unwrap(), e["user"]["name"].as_str().unwrap())).collect();
    assert_eq!(who, [("admin", "ANNA"), ("ANNA", "ANNA")]);
    server.stop().await;
}
