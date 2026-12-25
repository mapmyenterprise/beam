//! Invite links for a model (story 139).

mod common;

use archimate_core::edit::Command;
use archimate_core::sync::{ClientMsg, Role, ServerMsg};
use beam_server::auth::token_hash;
use beam_server::store::{Invite, Store};
use common::*;
use hyper::StatusCode;
use serde_json::{json, Value};
use std::net::SocketAddr;

const DAY: i64 = 24 * 60 * 60 * 1000;

async fn call(addr: SocketAddr, cookie: &str, method: &str, path: &str, body: Value) -> Resp {
    http(addr, method, path, &[("cookie", cookie), ("content-type", "application/json"), ("origin", &origin(addr))], body.to_string()).await
}

/// Create a link; returns (id, token).
async fn invite(addr: SocketAddr, cookie: &str, model: &str, body: Value) -> (String, String) {
    let r = call(addr, cookie, "POST", &format!("/api/models/{model}/invites"), body).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    (r.json()["id"].as_str().unwrap().into(), r.json()["token"].as_str().unwrap().into())
}

async fn accept(addr: SocketAddr, cookie: &str, model: &str, token: &str) -> Resp {
    call(addr, cookie, "POST", &format!("/api/models/{model}/invites/accept"), json!({ "token": token })).await
}

async fn role(addr: SocketAddr, cookie: &str, model: &str) -> Value {
    http(addr, "GET", &format!("/api/models/{model}"), &[("cookie", cookie)], "").await.json()["role"].clone()
}

fn code(r: &Resp) -> (StatusCode, String) {
    (r.status, r.json()["error"].as_str().unwrap_or_default().to_string())
}

fn invalid() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "invalid-invite".into())
}

#[tokio::test]
async fn a_link_gives_its_role_once_by_default() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let (olga, anna, bob) = (user(addr, &admin, "olga").await, user(addr, &admin, "anna").await, user(addr, &admin, "bob").await);
    let model = upload(addr, &olga, BASIC).await;
    let path = format!("/api/models/{model}/invites");
    let r = call(addr, &olga, "POST", &path, json!({ "role": "editor" })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let made = r.json();
    let token = made["token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert_eq!(made["path"], format!("m/{model}#invite={token}"));
    assert_eq!(made["expires"].as_i64().unwrap() - made["created"].as_i64().unwrap(), 7 * DAY);
    assert_eq!((&made["role"], &made["once"], &made["uses"], &made["createdBy"]), (&json!("editor"), &json!(true), &json!(0), &json!("OLGA")));

    // Only the hash is stored, and the list does not have the token either.
    let stored = store.invites(&model).unwrap();
    assert_eq!(stored[0].token_hash, token_hash(token));
    assert!(!format!("{stored:?}").contains(token));
    let list = http(addr, "GET", &path, &[("cookie", &olga)], "").await;
    assert_eq!(list.json().as_array().unwrap().len(), 1);
    assert!(!list.text().contains(token) && !list.text().contains(&stored[0].token_hash));

    // Somebody not signed in; the owner herself, who needs no role and does not use it up; Anna; then Bob is too late.
    assert_eq!(accept(addr, "", &model, token).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(accept(addr, &olga, &model, token).await.json()["role"], "owner");
    assert_eq!(role(addr, &anna, &model).await, Value::Null);
    let r = accept(addr, &anna, &model, token).await;
    assert_eq!((r.status, r.json()["id"].as_str(), r.json()["name"].as_str(), r.json()["role"].as_str()), {
        (StatusCode::OK, Some(model.as_str()), Some("Shared"), Some("editor"))
    });
    assert_eq!(role(addr, &anna, &model).await, "editor");
    assert_eq!(code(&accept(addr, &bob, &model, token).await), (StatusCode::GONE, "invite-used".into()));
    assert_eq!(role(addr, &bob, &model).await, Value::Null);
    assert_eq!(accept(addr, &anna, &model, token).await.status, StatusCode::OK, "opening the link again just opens the model");
    assert_eq!(http(addr, "GET", &path, &[("cookie", &olga)], "").await.json(), json!([]), "a used link is not open any more");
    server.stop().await;
}

#[tokio::test]
async fn a_link_for_many_works_until_it_expires() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let (anna, bob, carl) = (user(addr, &admin, "anna").await, user(addr, &admin, "bob").await, user(addr, &admin, "carl").await);
    let model = upload(addr, &admin, BASIC).await;
    let (_, token) = invite(addr, &admin, &model, json!({ "role": "viewer", "days": 30, "once": false })).await;
    for who in [&anna, &bob] {
        assert_eq!(accept(addr, who, &model, &token).await.json()["role"], "viewer");
    }
    let list = http(addr, "GET", &format!("/api/models/{model}/invites"), &[("cookie", &admin)], "").await.json();
    assert_eq!((&list[0]["uses"], &list[0]["once"]), (&json!(2), &json!(false)));

    // An expired link, put into the store as it would be days later.
    let owner = store.user_by_name(ADMIN.0).unwrap().unwrap().id;
    let old = Invite {
        id: "i-old".into(),
        model: model.clone(),
        role: Role::Editor,
        token_hash: token_hash("old-token"),
        created: 0,
        created_by: owner,
        expires: 7 * DAY,
        once: false,
        uses: 0,
    };
    store.create_invite(&old, &[]).unwrap();
    assert_eq!(code(&accept(addr, &carl, &model, "old-token").await), (StatusCode::GONE, "invite-expired".into()));
    assert_eq!(role(addr, &carl, &model).await, Value::Null);
    let list = http(addr, "GET", &format!("/api/models/{model}/invites"), &[("cookie", &admin)], "").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1, "expired links are not listed");
    server.stop().await;
}

#[tokio::test]
async fn revoked_unknown_and_other_models_links_are_invalid() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let model = upload(addr, &admin, BASIC).await;
    let other = upload(addr, &admin, BASIC).await;
    let (id, token) = invite(addr, &admin, &model, json!({ "role": "editor" })).await;
    assert_eq!(code(&accept(addr, &anna, &other, &token).await), invalid());
    assert_eq!(code(&accept(addr, &anna, "m-none", &token).await), invalid());
    assert_eq!(code(&accept(addr, &anna, &model, "0".repeat(64).as_str()).await), invalid());
    assert_eq!(code(&accept(addr, &anna, &model, &token_hash(&token)).await), invalid(), "the stored hash is no token");
    // Revoking needs the right model, too.
    assert_eq!(call(addr, &admin, "DELETE", &format!("/api/models/{other}/invites/{id}"), json!({})).await.status, StatusCode::NOT_FOUND);
    assert_eq!(call(addr, &admin, "DELETE", &format!("/api/models/{model}/invites/{id}"), json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&accept(addr, &anna, &model, &token).await), invalid());
    assert_eq!(role(addr, &anna, &model).await, Value::Null);
    server.stop().await;
}

#[tokio::test]
async fn only_owners_make_see_and_revoke_links() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let path = format!("/api/models/{model}/invites");
    let (id, _) = invite(addr, &admin, &model, json!({ "role": "editor" })).await;
    for (name, given) in [("vera", "viewer"), ("eva", "editor")] {
        let cookie = user(addr, &admin, name).await;
        grant(addr, &admin, &model, name, given).await;
        assert_eq!(call(addr, &cookie, "POST", &path, json!({ "role": "viewer" })).await.status, StatusCode::FORBIDDEN, "{given}");
        assert_eq!(http(addr, "GET", &path, &[("cookie", &cookie)], "").await.status, StatusCode::FORBIDDEN, "{given}");
        assert_eq!(call(addr, &cookie, "DELETE", &format!("{path}/{id}"), json!({})).await.status, StatusCode::FORBIDDEN, "{given}");
    }
    let stranger = user(addr, &admin, "sam").await;
    assert_eq!(call(addr, &stranger, "POST", &path, json!({ "role": "viewer" })).await.status, StatusCode::NOT_FOUND);
    for bad in [json!({ "role": "owner" }), json!({ "role": "viewer", "days": 0 }), json!({ "role": "viewer", "days": 366 })] {
        assert_eq!(code(&call(addr, &admin, "POST", &path, bad.clone()).await), (StatusCode::BAD_REQUEST, "bad-request".into()), "{bad}");
    }
    server.stop().await;
}

/// An owner who may no longer share cannot come back, or let others in, through a link made before.
#[tokio::test]
async fn the_links_of_a_former_owner_are_dead() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let model = upload(addr, &admin, BASIC).await;
    grant(addr, &admin, &model, "anna", "owner").await;
    let (_, token) = invite(addr, &anna, &model, json!({ "role": "editor", "once": false })).await;
    let r = call(addr, &admin, "DELETE", &format!("/api/models/{model}/grants/anna"), json!({})).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&accept(addr, &anna, &model, &token).await), invalid());
    let list = http(addr, "GET", &format!("/api/models/{model}/invites"), &[("cookie", &admin)], "").await.json();
    assert_eq!(list, json!([]));
    server.stop().await;
}

/// A viewer with the model open follows an editor link and can edit on the same connection; a link
/// never lowers a role.
#[tokio::test]
async fn a_link_raises_a_role_on_open_connections_and_never_lowers_one() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let anna = user(addr, &admin, "anna").await;
    grant(addr, &admin, &model, "anna", "viewer").await;
    let (mut ws, _, state) = joined(addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    let (_, editor) = invite(addr, &admin, &model, json!({ "role": "editor" })).await;
    let (_, viewer) = invite(addr, &admin, &model, json!({ "role": "viewer" })).await;
    assert_eq!(accept(addr, &anna, &model, &editor).await.json()["role"], "editor");
    send(&mut ws, &ClientMsg::Submit { tx: "tx-1".into(), base: 0, ids: None, command: Box::new(Command::Rename { id: customer, name: "Client".into() }) })
        .await;
    assert!(matches!(recv(&mut ws).await, ServerMsg::Ack { .. }));
    assert_eq!(accept(addr, &anna, &model, &viewer).await.json()["role"], "editor");
    assert_eq!(role(addr, &anna, &model).await, "editor");
    // It was not used up: Bob can still take it.
    let bob = user(addr, &admin, "bob").await;
    assert_eq!(accept(addr, &bob, &model, &viewer).await.json()["role"], "viewer");
    server.stop().await;
}
