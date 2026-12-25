//! User management (story 137) and changing your own password (story 138).

mod common;

use archimate_core::edit::{Command, EditError};
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::Config;
use common::*;
use hyper::StatusCode;
use serde_json::{json, Value};
use std::net::SocketAddr;

async fn call(addr: SocketAddr, cookie: &str, method: &str, path: &str, body: Value) -> Resp {
    http(addr, method, path, &[("cookie", cookie), ("content-type", "application/json"), ("origin", &origin(addr))], body.to_string()).await
}

async fn sign_in(addr: SocketAddr, name: &str, password: &str) -> Resp {
    call(addr, "", "POST", "/api/login", json!({ "username": name, "password": password })).await
}

async fn get(addr: SocketAddr, cookie: &str, path: &str) -> Resp {
    http(addr, "GET", path, &[("cookie", cookie)], "").await
}

/// The account called `name` in the administrator's list.
async fn account(addr: SocketAddr, admin: &str, name: &str) -> Value {
    let users = get(addr, admin, "/api/users").await.json();
    users.as_array().unwrap().iter().find(|u| u["username"] == name).cloned().unwrap_or(Value::Null)
}

async fn id_of(addr: SocketAddr, admin: &str, name: &str) -> String {
    account(addr, admin, name).await["id"].as_str().unwrap().to_string()
}

fn code(r: &Resp) -> (StatusCode, String) {
    (r.status, r.json()["error"].as_str().unwrap_or_default().to_string())
}

fn refused(reason: &str) -> ServerMsg {
    ServerMsg::Refused { reason: reason.into() }
}

fn rename(tx: &str, id: &str, name: &str) -> ClientMsg {
    ClientMsg::Submit { tx: tx.into(), base: 0, ids: None, command: Box::new(Command::Rename { id: id.into(), name: name.into() }) }
}

#[tokio::test]
async fn an_administrator_sees_accounts_with_their_last_sign_in() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let r = call(addr, &admin, "POST", "/api/users", json!({ "username": "anna", "password": "anna-password", "name": "Anna" })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let created = r.json();
    assert_eq!((&created["lastSignIn"], &created["disabled"], &created["admin"]), (&Value::Null, &json!(false), &json!(false)));
    assert_eq!(account(addr, &admin, "anna").await, created);
    login(addr, "anna", "anna-password").await;
    let anna = account(addr, &admin, "anna").await;
    assert!(anna["lastSignIn"].as_i64().unwrap() >= anna["created"].as_i64().unwrap(), "{anna}");
    server.stop().await;
}

#[tokio::test]
async fn only_administrators_manage_accounts() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let bob = user(addr, &admin, "bob").await;
    let id = id_of(addr, &admin, "bob").await;
    let path = format!("/api/users/{id}");
    for (method, path, body) in [
        ("PATCH", path.clone(), json!({ "admin": true })),
        ("PATCH", format!("/api/users/{}", id_of(addr, &admin, "anna").await), json!({ "admin": true })),
        ("DELETE", path.clone(), json!({})),
        ("POST", format!("{path}/password"), json!({ "password": "another-password" })),
    ] {
        assert_eq!(code(&call(addr, &anna, method, &path, body.clone()).await), (StatusCode::FORBIDDEN, "forbidden".into()), "{method} {path}");
        assert_eq!(call(addr, "", method, &path, body).await.status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
    assert_eq!(get(addr, &bob, "/api/me").await.status, StatusCode::OK, "nothing happened to Bob");
    let missing = call(addr, &admin, "PATCH", "/api/users/u-none", json!({ "admin": true })).await;
    assert_eq!(code(&missing), (StatusCode::NOT_FOUND, "not-found".into()));
    // A field this endpoint does not know is refused, not ignored.
    assert!(call(addr, &admin, "PATCH", &path, json!({ "password": "sneaked-in-here" })).await.status.is_client_error());
    let named = call(addr, &admin, "PATCH", &path, json!({ "name": " Robert " })).await;
    assert_eq!((named.status, named.json()["name"].as_str()), (StatusCode::OK, Some("Robert")));
    assert_eq!(code(&call(addr, &admin, "PATCH", &path, json!({ "name": " " })).await), (StatusCode::BAD_REQUEST, "bad-request".into()));
    server.stop().await;
}

#[tokio::test]
async fn a_reset_password_replaces_the_old_one_and_ends_the_sessions() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let anna = user(addr, &admin, "anna").await;
    grant(addr, &admin, &model, "anna", "editor").await;
    let (mut ws, _, _) = joined(addr, &model, &anna, None).await;
    let path = format!("/api/users/{}/password", id_of(addr, &admin, "anna").await);
    assert_eq!(code(&call(addr, &admin, "POST", &path, json!({ "password": "short" })).await), (StatusCode::BAD_REQUEST, "bad-request".into()));
    assert_eq!(get(addr, &anna, "/api/me").await.status, StatusCode::OK, "a refused reset changes nothing");
    assert_eq!(call(addr, &admin, "POST", &path, json!({ "password": "from-the-admin" })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(recv(&mut ws).await, refused("signed-out"));
    assert!(closed(&mut ws).await);
    assert_eq!(get(addr, &anna, "/api/me").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(addr, "anna", "anna-password").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(addr, "anna", "from-the-admin").await.status, StatusCode::OK);
    // Your own password needs the current one.
    let own = format!("/api/users/{}/password", id_of(addr, &admin, ADMIN.0).await);
    assert_eq!(call(addr, &admin, "POST", &own, json!({ "password": "without-the-old" })).await.status, StatusCode::BAD_REQUEST);
    server.stop().await;
}

#[tokio::test]
async fn a_disabled_user_is_out_at_once_and_back_when_enabled() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let anna = user(addr, &admin, "anna").await;
    grant(addr, &admin, &model, "anna", "editor").await;
    let (mut ws, _, _) = joined(addr, &model, &anna, None).await;
    // Another connection that is open but has not joined yet.
    let mut waiting = connect(addr, &model, Some(&anna), Some(&origin(addr))).await.unwrap();
    let path = format!("/api/users/{}", id_of(addr, &admin, "anna").await);
    let r = call(addr, &admin, "PATCH", &path, json!({ "disabled": true })).await;
    assert_eq!((r.status, r.json()["disabled"].as_bool()), (StatusCode::OK, Some(true)));
    assert_eq!(recv(&mut ws).await, refused("signed-out"));
    send(&mut waiting, &join(&model, None)).await;
    assert_eq!(recv(&mut waiting).await, refused("signed-out"), "no model for a disabled account");
    assert_eq!(get(addr, &anna, "/api/me").await.status, StatusCode::UNAUTHORIZED);
    let wrong = sign_in(addr, "anna", "not-the-password").await;
    let right = sign_in(addr, "anna", "anna-password").await;
    assert_eq!((right.status, right.body), (StatusCode::UNAUTHORIZED, wrong.body), "the answer of a wrong password");
    // Enabled again: the same password and role.
    assert_eq!(call(addr, &admin, "PATCH", &path, json!({ "disabled": false })).await.status, StatusCode::OK);
    let anna = login(addr, "anna", "anna-password").await;
    assert_eq!(get(addr, &anna, &format!("/api/models/{model}")).await.json()["role"], "editor");
    server.stop().await;
}

#[tokio::test]
async fn a_deleted_user_leaves_the_history_as_former_user() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let anna = user(addr, &admin, "anna").await;
    grant(addr, &admin, &model, "anna", "editor").await;
    let (mut ws, _, state) = joined(addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(&mut ws, &rename("tx-1", &customer, "Client")).await;
    let ServerMsg::Ack { applied } = recv(&mut ws).await else { panic!() };
    let id = id_of(addr, &admin, "anna").await;
    assert_eq!(applied.author, id);
    let authors = format!("/api/models/{model}/authors");
    assert_eq!(get(addr, &anna, &authors).await.json(), json!([{ "id": id, "name": "ANNA", "former": null }]));

    assert_eq!(call(addr, &admin, "DELETE", &format!("/api/users/{id}"), json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(recv(&mut ws).await, refused("signed-out"));
    assert_eq!(get(addr, &anna, "/api/me").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(addr, "anna", "anna-password").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(account(addr, &admin, "anna").await, Value::Null);
    // The change is still there, by the same pseudonymous id, without the name.
    assert_eq!(beam_server::store::Store::transactions_after(&*store, &model, 0).unwrap()[0].author, id);
    assert_eq!(get(addr, &admin, &authors).await.json(), json!([{ "id": id, "name": "Former user #1", "former": 1 }]));
    // A new Anna is somebody else, without the old one's roles.
    let anna = user(addr, &admin, "anna").await;
    assert_ne!(id_of(addr, &admin, "anna").await, id);
    assert_eq!(get(addr, &anna, &authors).await.status, StatusCode::NOT_FOUND);
    assert_eq!(call(addr, &admin, "DELETE", &format!("/api/users/{id}"), json!({})).await.status, StatusCode::NOT_FOUND);
    server.stop().await;
}

#[tokio::test]
async fn administrator_rights_are_granted_and_revoked_also_on_open_connections() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let other = upload(addr, &admin, BASIC).await;
    let anna = user(addr, &admin, "anna").await;
    grant(addr, &admin, &model, "anna", "viewer").await;
    let path = format!("/api/users/{}", id_of(addr, &admin, "anna").await);
    let (mut a, _, state) = joined(addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(&mut a, &rename("tx-1", &customer, "Client")).await;
    assert_eq!(recv(&mut a).await, ServerMsg::Reject { tx: "tx-1".into(), error: EditError::Forbidden });

    assert_eq!(call(addr, &admin, "PATCH", &path, json!({ "admin": true })).await.json()["admin"], true);
    send(&mut a, &rename("tx-2", &customer, "Client")).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }), "an administrator owns every model");
    let (mut b, _, _) = joined(addr, &other, &anna, None).await;
    assert_eq!(get(addr, &anna, "/api/users").await.status, StatusCode::OK);

    assert_eq!(call(addr, &admin, "PATCH", &path, json!({ "admin": false })).await.json()["admin"], false);
    assert_eq!(recv(&mut b).await, refused("no-access"), "no role of her own on the other model");
    send(&mut a, &rename("tx-3", &customer, "Buyer")).await;
    assert_eq!(recv(&mut a).await, ServerMsg::Reject { tx: "tx-3".into(), error: EditError::Forbidden }, "a viewer again");
    assert_eq!(get(addr, &anna, "/api/users").await.status, StatusCode::FORBIDDEN);
    server.stop().await;
}

#[tokio::test]
async fn the_last_administrator_stays() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let me = format!("/api/users/{}", id_of(addr, &admin, ADMIN.0).await);
    let last = (StatusCode::CONFLICT, "last-admin".to_string());
    let anna = user(addr, &admin, "anna").await;
    let annas = format!("/api/users/{}", id_of(addr, &admin, "anna").await);
    // A disabled administrator does not count.
    call(addr, &admin, "PATCH", &annas, json!({ "admin": true, "disabled": true })).await;
    assert_eq!(code(&call(addr, &admin, "PATCH", &me, json!({ "admin": false })).await), last);
    assert_eq!(code(&call(addr, &admin, "PATCH", &me, json!({ "disabled": true })).await), last);
    assert_eq!(code(&call(addr, &admin, "DELETE", &me, json!({})).await), last);
    assert_eq!(get(addr, &anna, "/api/me").await.status, StatusCode::UNAUTHORIZED);
    // With a second one, two administrators removing each other at once: one of them stays.
    call(addr, &admin, "PATCH", &annas, json!({ "disabled": false })).await;
    let anna = login(addr, "anna", "anna-password").await;
    let (a, b) = tokio::join!(call(addr, &admin, "DELETE", &annas, json!({})), call(addr, &anna, "DELETE", &me, json!({})));
    assert_eq!([a.status, b.status].iter().filter(|s| **s == StatusCode::NO_CONTENT).count(), 1, "{} {}", a.status, b.status);
    server.stop().await;
}

/// The configured administrator is for the first start: deleted later, they do not come back with
/// the password of the configuration.
#[tokio::test]
async fn a_deleted_first_administrator_does_not_return_at_a_restart() {
    let (first, store) = start().await;
    let addr = first.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let annas = id_of(addr, &admin, "anna").await;
    call(addr, &admin, "PATCH", &format!("/api/users/{annas}"), json!({ "admin": true })).await;
    let me = id_of(addr, &admin, ADMIN.0).await;
    assert_eq!(call(addr, &anna, "DELETE", &format!("/api/users/{me}"), json!({})).await.status, StatusCode::NO_CONTENT);
    first.stop().await;
    let second = beam_server::spawn(config(), store.clone()).await.unwrap();
    assert_eq!(sign_in(second.addr, ADMIN.0, ADMIN.1).await.status, StatusCode::UNAUTHORIZED);
    second.stop().await;
    // The rescue in docs/operations/server.md: nobody is an administrator any more, so the
    // configured account becomes one, with the configured password.
    let change = beam_server::store::UserChange { admin: Some(false), ..Default::default() };
    beam_server::store::Store::update_user(&*store, &annas, &change, &[]).unwrap();
    let rescue = Config { admin_user: Some("anna".into()), admin_password: Some("rescued-password".into()), ..config() };
    let third = beam_server::spawn(rescue, store).await.unwrap();
    let anna = login(third.addr, "anna", "rescued-password").await;
    assert_eq!(get(third.addr, &anna, "/api/me").await.json()["admin"], true);
    third.stop().await;
}

#[tokio::test]
async fn changing_your_password_ends_your_other_sessions() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let here = user(addr, &admin, "anna").await;
    grant(addr, &admin, &model, "anna", "editor").await;
    let there = login(addr, "anna", "anna-password").await;
    let (mut ws_here, _, _) = joined(addr, &model, &here, None).await;
    let (mut ws_there, _, _) = joined(addr, &model, &there, None).await;
    assert!(matches!(recv(&mut ws_here).await, ServerMsg::PeerJoined { .. }));
    let change = |cookie: String, current: &str, new: &str| {
        let body = json!({ "current": current, "new": new });
        async move { call(addr, &cookie, "POST", "/api/me/password", body).await }
    };
    assert_eq!(change(String::new(), "anna-password", "my-own-password").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&change(here.clone(), "wrong", "my-own-password").await), (StatusCode::FORBIDDEN, "wrong-password".into()));
    assert_eq!(code(&change(here.clone(), "anna-password", "short").await), (StatusCode::BAD_REQUEST, "bad-request".into()));
    assert_eq!(code(&change(here.clone(), "anna-password", &"x".repeat(1025)).await), (StatusCode::BAD_REQUEST, "bad-request".into()));
    assert_eq!(code(&change(here.clone(), "anna-password", "anna-password").await), (StatusCode::BAD_REQUEST, "bad-request".into()));
    assert_eq!(get(addr, &there, "/api/me").await.status, StatusCode::OK, "nothing changed so far");

    assert_eq!(change(here.clone(), "anna-password", "my-own-password").await.status, StatusCode::NO_CONTENT);
    assert_eq!(get(addr, &here, "/api/me").await.status, StatusCode::OK, "this session goes on");
    assert_eq!(get(addr, &there, "/api/me").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(recv(&mut ws_there).await, refused("signed-out"));
    assert!(matches!(recv(&mut ws_here).await, ServerMsg::PeerLeft { .. }), "her connection here stays");
    assert_eq!(get(addr, &admin, "/api/me").await.status, StatusCode::OK, "other users stay signed in");
    assert_eq!(sign_in(addr, "anna", "anna-password").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(sign_in(addr, "anna", "my-own-password").await.status, StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn guessing_the_current_password_is_limited_like_signing_in() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    for _ in 0..5 {
        let r = call(addr, &anna, "POST", "/api/me/password", json!({ "current": "guess", "new": "my-own-password" })).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
    }
    let right = json!({ "current": "anna-password", "new": "my-own-password" });
    assert_eq!(code(&call(addr, &anna, "POST", "/api/me/password", right).await), (StatusCode::TOO_MANY_REQUESTS, "too-many-attempts".into()));
    // The same count as for signing in.
    assert_eq!(sign_in(addr, "anna", "anna-password").await.status, StatusCode::TOO_MANY_REQUESTS);
    server.stop().await;
}

#[tokio::test]
async fn signing_out_closes_the_connections_of_that_session_only() {
    let (server, _) = start().await;
    let addr = server.addr;
    let one = login(addr, ADMIN.0, ADMIN.1).await;
    let two = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &one, BASIC).await;
    let (mut a, _, _) = joined(addr, &model, &one, None).await;
    let (mut b, _, _) = joined(addr, &model, &two, None).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));
    assert_eq!(call(addr, &one, "POST", "/api/logout", json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(recv(&mut a).await, refused("signed-out"));
    assert!(matches!(recv(&mut b).await, ServerMsg::PeerLeft { .. }));
    server.stop().await;
}
