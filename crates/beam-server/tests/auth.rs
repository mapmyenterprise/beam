//! Accounts, sessions and roles (backlog 71 step 1, 19.7; NFR SEC-4, SEC-5, SEC-6).

mod common;

use archimate_core::edit::{Command, EditError};
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::Config;
use common::*;
use hyper::StatusCode;

fn login_body(user: &str, password: &str) -> String {
    serde_json::json!({ "username": user, "password": password }).to_string()
}

async fn try_login(addr: std::net::SocketAddr, user: &str, password: &str) -> Resp {
    http(addr, "POST", "/api/login", &[("content-type", "application/json"), ("origin", &origin(addr))], login_body(user, password)).await
}

#[tokio::test]
async fn a_wrong_password_and_an_unknown_user_get_the_same_generic_error() {
    let (server, _) = start().await;
    let addr = server.addr;
    let wrong = try_login(addr, ADMIN.0, "not-the-password").await;
    let unknown = try_login(addr, "nobody", "not-the-password").await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.body, unknown.body);
    assert_eq!(wrong.json()["error"], "invalid-credentials");
    assert_eq!(wrong.json()["message"], "Wrong user name or password");
    assert!(wrong.headers.get("set-cookie").is_none());
    // User names are not case-sensitive.
    assert_eq!(try_login(addr, "ADMIN", ADMIN.1).await.status, StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn too_many_failed_sign_ins_lock_the_account_for_a_minute() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let _anna = user(addr, &admin, "anna").await;
    for _ in 0..5 {
        assert_eq!(try_login(addr, "anna", "guess").await.status, StatusCode::UNAUTHORIZED);
    }
    // Now even the right password is refused, with its own generic answer.
    let r = try_login(addr, "anna", "anna-password").await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too-many-attempts")));
    // Unknown names count the same way, so the answer does not tell which names exist.
    for _ in 0..5 {
        try_login(addr, "ghost", "guess").await;
    }
    assert_eq!(try_login(addr, "ghost", "guess").await.status, StatusCode::TOO_MANY_REQUESTS);
    server.stop().await;
}

/// Tries sent at the same time count like tries one after the other.
#[tokio::test]
async fn parallel_sign_ins_count_too() {
    let (server, _) = start().await;
    let addr = server.addr;
    let tries: Vec<_> = (0..15).map(|_| tokio::spawn(try_login(addr, ADMIN.0, "guess"))).collect();
    let mut checked = 0;
    for t in tries {
        checked += usize::from(t.await.unwrap().status == StatusCode::UNAUTHORIZED);
    }
    assert_eq!(checked, 5);
    server.stop().await;
}

#[tokio::test]
async fn too_many_failures_from_one_address_are_limited_too() {
    let (server, _) = start_with(Config { login_failures_per_ip_per_minute: 3, ..config() }).await;
    let addr = server.addr;
    for name in ["a1", "a2", "a3"] {
        assert_eq!(try_login(addr, name, "guess").await.status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(try_login(addr, ADMIN.0, ADMIN.1).await.status, StatusCode::TOO_MANY_REQUESTS);
    server.stop().await;
}

#[tokio::test]
async fn the_session_cookie_is_secure_rotated_at_sign_in_and_ended_at_sign_out() {
    let (server, _) = start().await;
    let addr = server.addr;
    let r = try_login(addr, ADMIN.0, ADMIN.1).await;
    let set = r.headers["set-cookie"].to_str().unwrap().to_string();
    assert!(set.starts_with("__Host-beam="), "{set}");
    for part in ["; Path=/", "; HttpOnly", "; SameSite=Lax", "; Secure", "; Max-Age=43200"] {
        assert!(set.contains(part), "{set} lacks {part}");
    }
    assert!(!set.contains("Domain="));
    let first = set.split(';').next().unwrap().to_string();
    let me = http(addr, "GET", "/api/me", &[("cookie", &first)], "").await;
    assert_eq!((me.json()["username"].as_str(), me.json()["admin"].as_bool()), (Some("admin"), Some(true)));

    // Signing in again from the same browser: a new token, the old one is gone.
    let r =
        http(addr, "POST", "/api/login", &[("cookie", &first), ("content-type", "application/json"), ("origin", &origin(addr))], login_body(ADMIN.0, ADMIN.1))
            .await;
    let second = r.headers["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    assert_ne!(first, second);
    assert_eq!(http(addr, "GET", "/api/me", &[("cookie", &first)], "").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(http(addr, "GET", "/api/me", &[("cookie", &second)], "").await.status, StatusCode::OK);

    // Signing out ends the session on the server and clears the cookie.
    let r = http(addr, "POST", "/api/logout", &[("cookie", &second), ("origin", &origin(addr))], "").await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(r.headers["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
    assert_eq!(http(addr, "GET", "/api/me", &[("cookie", &second)], "").await.status, StatusCode::UNAUTHORIZED);
    server.stop().await;
}

#[tokio::test]
async fn plain_http_development_uses_a_cookie_without_secure() {
    let (server, _) = start_with(Config { cookie_secure: false, ..config() }).await;
    let set = try_login(server.addr, ADMIN.0, ADMIN.1).await.headers["set-cookie"].to_str().unwrap().to_string();
    assert!(set.starts_with("beam=") && !set.contains("Secure"), "{set}");
    server.stop().await;
}

#[tokio::test]
async fn the_websocket_needs_a_session_and_an_allowed_origin() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let o = origin(addr);
    assert_eq!(connect(addr, &model, None, Some(&o)).await.err(), Some(StatusCode::UNAUTHORIZED));
    assert_eq!(connect(addr, &model, Some("__Host-beam=forged"), Some(&o)).await.err(), Some(StatusCode::UNAUTHORIZED));
    // Cross-site WebSocket hijacking: a page elsewhere using the user's cookie.
    assert_eq!(connect(addr, &model, Some(&admin), Some("https://evil.example")).await.err(), Some(StatusCode::FORBIDDEN));
    assert_eq!(connect(addr, &model, Some(&admin), None).await.err(), Some(StatusCode::FORBIDDEN));
    assert!(connect(addr, &model, Some(&admin), Some(&o)).await.is_ok());
    server.stop().await;

    // With configured origins, only those.
    let (server, _) = start_with(Config { allowed_origins: vec!["https://beam.example".into()], ..config() }).await;
    let addr = server.addr;
    let site = [("content-type", "application/json"), ("origin", "https://beam.example")];
    let r = http(addr, "POST", "/api/login", &site, login_body(ADMIN.0, ADMIN.1)).await;
    let admin = r.headers["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let r = http(addr, "POST", "/api/models", &[("cookie", &admin), ("origin", "https://beam.example")], BASIC.to_string()).await;
    let model = r.json()["id"].as_str().unwrap().to_string();
    // The server's own address is not one of them.
    assert_eq!(try_login(addr, ADMIN.0, ADMIN.1).await.status, StatusCode::FORBIDDEN);
    assert_eq!(connect(addr, &model, Some(&admin), Some(&origin(addr))).await.err(), Some(StatusCode::FORBIDDEN));
    assert!(connect(addr, &model, Some(&admin), Some("https://beam.example")).await.is_ok());
    server.stop().await;
}

#[tokio::test]
async fn changing_requests_from_a_foreign_origin_are_refused() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let r = http(addr, "POST", "/api/models", &[("cookie", &admin), ("origin", "https://evil.example")], BASIC.to_string()).await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::FORBIDDEN, Some("origin")));
    let r = http(addr, "POST", "/api/logout", &[("cookie", &admin), ("origin", "https://evil.example")], "").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(http(addr, "GET", "/api/me", &[("cookie", &admin)], "").await.status, StatusCode::OK, "the session survived");
    // Reading is fine from anywhere (the cookie is SameSite=Lax), and tools send no Origin.
    assert_eq!(http(addr, "GET", "/api/models", &[("cookie", &admin), ("origin", "https://evil.example")], "").await.status, StatusCode::OK);
    assert_eq!(http(addr, "POST", "/api/models", &[("cookie", &admin)], BASIC.to_string()).await.status, StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn only_an_administrator_creates_users() {
    let (server, _) = start().await;
    let addr = server.addr;
    let o = origin(addr);
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let new = |name: &str, password: &str| serde_json::json!({ "username": name, "password": password }).to_string();
    let post = |cookie: String, body: String| {
        let o = o.clone();
        async move { http(addr, "POST", "/api/users", &[("cookie", &cookie), ("content-type", "application/json"), ("origin", &o)], body).await }
    };
    assert_eq!(post(anna.clone(), new("bob", "bob-password")).await.status, StatusCode::FORBIDDEN);
    assert_eq!(http(addr, "GET", "/api/users", &[("cookie", &anna)], "").await.status, StatusCode::FORBIDDEN);
    assert_eq!(post(admin.clone(), new("anna", "another-password")).await.status, StatusCode::CONFLICT);
    let r = post(admin.clone(), new("bob", "short")).await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::BAD_REQUEST, Some("bad-request")));
    assert_eq!(post(admin.clone(), new("Bad Name!", "long enough")).await.status, StatusCode::BAD_REQUEST);
    let users = http(addr, "GET", "/api/users", &[("cookie", &admin)], "").await.json();
    let names: Vec<&str> = users.as_array().unwrap().iter().map(|u| u["username"].as_str().unwrap()).collect();
    assert_eq!(names, ["admin", "anna"]);
    assert!(users.to_string().find("argon2").is_none(), "no password hashes in answers");
    server.stop().await;
}

#[tokio::test]
async fn viewers_follow_but_their_submits_are_rejected() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let vera = user(addr, &admin, "vera").await;
    grant(addr, &admin, &model, "vera", "viewer").await;
    let (mut owner, _, state) = joined(addr, &model, &admin, None).await;
    let (mut viewer, joined_msg, _) = joined(addr, &model, &vera, None).await;
    assert!(matches!(joined_msg, ServerMsg::Joined { you, .. } if you.role == archimate_core::sync::Role::Viewer));
    assert!(matches!(recv(&mut owner).await, ServerMsg::PeerJoined { .. }));
    let customer = element(&snapshot_model(&state).1, "Customer");

    send(
        &mut viewer,
        &ClientMsg::Submit { tx: "tx-v1".into(), base: 0, ids: None, command: Box::new(Command::Rename { id: customer.clone(), name: "Mine".into() }) },
    )
    .await;
    assert_eq!(recv(&mut viewer).await, ServerMsg::Reject { tx: "tx-v1".into(), error: EditError::Forbidden });
    send(&mut viewer, &ClientMsg::Undo { tx: "tx-v2".into(), base: 0, of: 1 }).await;
    assert_eq!(recv(&mut viewer).await, ServerMsg::Reject { tx: "tx-v2".into(), error: EditError::Forbidden });
    // The owner's change reaches the viewer.
    send(
        &mut owner,
        &ClientMsg::Submit { tx: "tx-o1".into(), base: 0, ids: None, command: Box::new(Command::Rename { id: customer.clone(), name: "Client".into() }) },
    )
    .await;
    assert!(matches!(recv(&mut owner).await, ServerMsg::Ack { applied } if applied.version == 1));
    assert!(matches!(recv(&mut viewer).await, ServerMsg::Applied { applied } if applied.version == 1));
    // A viewer may download, not share.
    assert_eq!(http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &vera)], "").await.status, StatusCode::OK);
    assert_eq!(http(addr, "GET", &format!("/api/models/{model}/grants"), &[("cookie", &vera)], "").await.status, StatusCode::FORBIDDEN);
    server.stop().await;
}

#[tokio::test]
async fn owners_share_and_role_changes_reach_open_connections() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let bob = user(addr, &admin, "bob").await;
    // Anna uploads: she owns it and shares it.
    let model = upload(addr, &anna, BASIC).await;
    grant(addr, &anna, &model, "bob", "editor").await;
    let grants = http(addr, "GET", &format!("/api/models/{model}/grants"), &[("cookie", &anna)], "").await.json();
    let roles: Vec<(String, String)> =
        grants.as_array().unwrap().iter().map(|g| (g["user"]["username"].as_str().unwrap().into(), g["role"].as_str().unwrap().into())).collect();
    assert!(roles.contains(&("anna".into(), "owner".into())) && roles.contains(&("bob".into(), "editor".into())), "{roles:?}");

    // An editor cannot share; nobody can remove the last owner; unknown users are 404.
    let o = origin(addr);
    let put = |cookie: &str, who: &str, role: &str| {
        let (cookie, who, role, o, model) = (cookie.to_string(), who.to_string(), role.to_string(), o.clone(), model.clone());
        async move {
            http(
                addr,
                "PUT",
                &format!("/api/models/{model}/grants/{who}"),
                &[("cookie", &cookie), ("content-type", "application/json"), ("origin", &o)],
                serde_json::json!({ "role": role }).to_string(),
            )
            .await
        }
    };
    assert_eq!(put(&bob, "bob", "owner").await.status, StatusCode::FORBIDDEN);
    let r = put(&anna, "anna", "editor").await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::CONFLICT, Some("last-owner")));
    assert_eq!(put(&anna, "nobody", "editor").await.status, StatusCode::NOT_FOUND);

    // Bob is connected; demoted to viewer, his next submit is rejected; removed, he is refused.
    let (mut b, _, state) = joined(addr, &model, &bob, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    assert_eq!(put(&anna, "bob", "viewer").await.status, StatusCode::NO_CONTENT);
    send(&mut b, &ClientMsg::Submit { tx: "tx-b1".into(), base: 0, ids: None, command: Box::new(Command::Rename { id: customer.clone(), name: "X".into() }) })
        .await;
    assert_eq!(recv(&mut b).await, ServerMsg::Reject { tx: "tx-b1".into(), error: EditError::Forbidden });
    let r = http(addr, "DELETE", &format!("/api/models/{model}/grants/bob"), &[("cookie", &anna), ("origin", &o)], "").await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(recv(&mut b).await, ServerMsg::Refused { reason: "no-access".into() });
    assert!(closed(&mut b).await);
    assert_eq!(http(addr, "GET", &format!("/api/models/{model}"), &[("cookie", &bob)], "").await.status, StatusCode::NOT_FOUND);
    server.stop().await;
}
