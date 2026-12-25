//! Personal access tokens and the public REST API `/api/v1` (story 65), against the real server.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use archimate_core::batch::COMMANDS;
use archimate_core::edit::Command;
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::auth::{new_access_token, token_hash};
use beam_server::store::{AccessToken, Scope, Store};
use beam_server::v1::{endpoints, CODES};
use beam_server::Config;
use common::*;
use hyper::StatusCode;
use serde_json::{json, Value};

const DAY: i64 = 24 * 60 * 60 * 1000;
/// An address the API answers without a token.
const DOCUMENT: &str = "/openapi.json";

async fn rename(ws: &mut Ws, tx: &str, base: u64, id: &str, name: &str) {
    send(ws, &ClientMsg::Submit { tx: tx.into(), base, ids: None, command: Box::new(Command::Rename { id: id.into(), name: name.into() }) }).await;
    assert!(matches!(recv(ws).await, ServerMsg::Ack { .. }));
}

// ───────────────────────── tokens ─────────────────────────

#[tokio::test]
async fn a_token_is_shown_once_stored_hashed_listed_and_revoked() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let (anna, bob) = (user(addr, &admin, "anna").await, user(addr, &admin, "bob").await);
    let r = call(addr, &anna, "POST", "/api/me/tokens", json!({ "name": " Nightly export ", "days": 30, "scopes": ["model:read"] })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.headers["cache-control"], "no-store");
    let made = r.json();
    let (id, token) = (made["id"].as_str().unwrap(), made["token"].as_str().unwrap());
    let secret = token.strip_prefix("beam_pat_").unwrap();
    assert!(secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!((&made["name"], &made["scopes"], &made["lastUsed"]), (&json!("Nightly export"), &json!(["model:read"]), &Value::Null));
    assert_eq!(made["expires"].as_i64().unwrap() - made["created"].as_i64().unwrap(), 30 * DAY);

    // Neither the store nor the list has it.
    let anna_id = store.user_by_name("anna").unwrap().unwrap().id;
    let stored = store.tokens(&anna_id).unwrap();
    assert_eq!(stored[0].token_hash, token_hash(token));
    assert!(!format!("{stored:?}").contains(secret));
    let list = http(addr, "GET", "/api/me/tokens", &[("cookie", &anna)], "").await;
    assert_eq!((list.json()[0]["id"].as_str(), list.json().as_array().unwrap().len()), (Some(id), 1));
    assert!(!list.text().contains(secret) && !list.text().contains(&stored[0].token_hash));

    // It works, the list says so, and the time is not written again with every request.
    assert_eq!(api(addr, token, "/models").await.status, StatusCode::OK);
    let used = store.tokens(&anna_id).unwrap()[0].last_used;
    assert!(used.is_some());
    assert_eq!(api(addr, token, "/models").await.status, StatusCode::OK);
    assert_eq!(store.tokens(&anna_id).unwrap()[0].last_used, used);

    // Bob, and even the administrator, do not see it and cannot revoke it.
    for other in [&bob, &admin] {
        assert_eq!(http(addr, "GET", "/api/me/tokens", &[("cookie", other)], "").await.json(), json!([]));
        assert_eq!(call(addr, other, "DELETE", &format!("/api/me/tokens/{id}"), json!(null)).await.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(call(addr, &anna, "DELETE", &format!("/api/me/tokens/{id}"), json!(null)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&api(addr, token, "/models").await), problem(401, "invalid-token"));

    for wrong in [
        json!({ "name": " " }),
        json!({ "name": "x".repeat(101) }),
        json!({ "name": "x", "days": 0 }),
        json!({ "name": "x", "days": 366 }),
        json!({ "name": "x", "scopes": [] }),
        json!({ "name": "x", "scopes": ["model:write"] }),
        json!({ "name": "x", "user": "admin" }),
    ] {
        let r = call(addr, &anna, "POST", "/api/me/tokens", wrong.clone()).await;
        assert!(r.status.is_client_error(), "{wrong}: {}", r.status);
    }
    for _ in 0..50 {
        make_token(addr, &anna).await;
    }
    let r = call(addr, &anna, "POST", "/api/me/tokens", json!({ "name": "one more" })).await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::CONFLICT, Some("too-many-tokens")));
    server.stop().await;
}

#[tokio::test]
async fn only_a_live_token_opens_the_api() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let model = upload(addr, &anna, BASIC).await;
    let path = format!("/models/{model}");
    let (_, token) = make_token(addr, &anna).await;
    assert_eq!(api(addr, &token, &path).await.status, StatusCode::OK);

    // Without a token, also with the session cookie of the owner.
    for headers in [vec![], vec![("cookie", anna.as_str())]] {
        let r = http(addr, "GET", &format!("/api/v1{path}"), &headers, "").await;
        assert_eq!(code(&r), problem(401, "missing-token"));
        assert_eq!(r.headers["www-authenticate"], "Bearer realm=\"beam\"");
    }
    // In the URL it does not count and is not repeated.
    let r = http(addr, "GET", &format!("/api/v1/models?access_token={token}"), &[], "").await;
    assert_eq!(code(&r), problem(401, "missing-token"));

    // Mangled: too short, too long, another digit, other case, without the prefix, another scheme.
    let secret = token.strip_prefix("beam_pat_").unwrap();
    let last = if secret.ends_with('0') { "1" } else { "0" };
    let wrong = [
        token[..token.len() - 1].to_string(),
        format!("{token}0"),
        format!("{}{last}", &token[..token.len() - 1]),
        token.to_uppercase(),
        secret.to_string(),
        token_hash(&token),
        String::new(),
        new_access_token(),
    ];
    for t in &wrong {
        let r = api(addr, t, &path).await;
        assert_eq!(code(&r), problem(401, "invalid-token"), "{t}");
        assert!(r.headers["www-authenticate"].to_str().unwrap().contains("invalid_token"));
        assert!(t.is_empty() || !r.text().contains(t.as_str()), "the answer repeats the token");
    }
    let basic = http(addr, "GET", &format!("/api/v1{path}"), &[("authorization", &format!("Basic {token}"))], "").await;
    assert_eq!(code(&basic), problem(401, "invalid-token"));

    // Expired, and without the scope, as they would be in the store.
    let owner = store.user_by_name("anna").unwrap().unwrap().id;
    let put = |id: &str, scopes: Vec<Scope>, expires: i64| {
        let token = new_access_token();
        let info =
            AccessToken { id: id.into(), user: owner.clone(), name: id.into(), scopes, token_hash: token_hash(&token), created: 0, expires, last_used: None };
        store.create_token(&info, &[]).unwrap();
        token
    };
    let old = put("t-old", vec![Scope::Read], 7 * DAY);
    assert_eq!(code(&api(addr, &old, &path).await), problem(401, "token-expired"));
    let none = put("t-none", vec![], i64::MAX);
    assert_eq!(code(&api(addr, &none, &path).await), problem(403, "insufficient-scope"));

    // A disabled account: refused, also for an expired token the same. Enabled again it works again.
    let user_path = format!("/api/users/{owner}");
    assert_eq!(call(addr, &admin, "PATCH", &user_path, json!({ "disabled": true })).await.status, StatusCode::OK);
    for t in [&token, &old] {
        assert_eq!(code(&api(addr, t, &path).await), problem(401, "invalid-token"));
    }
    call(addr, &admin, "PATCH", &user_path, json!({ "disabled": false })).await;
    assert_eq!(api(addr, &token, &path).await.status, StatusCode::OK);
    // Deleted: gone for good.
    assert_eq!(call(addr, &admin, "DELETE", &user_path, json!(null)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&api(addr, &token, &path).await), problem(401, "invalid-token"));
    assert!(store.tokens(&owner).unwrap().is_empty());
    server.stop().await;
}

#[tokio::test]
async fn a_token_may_what_its_user_may_at_that_moment() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let (anna, bob) = (user(addr, &admin, "anna").await, user(addr, &admin, "bob").await);
    let model = upload(addr, &anna, BASIC).await;
    let (_, token) = make_token(addr, &bob).await;
    let paths = |model: &str| {
        ["", "/objects", "/objects/id-1", "/views/id-1", "/export?format=oef", "/transactions?since=0", "/events", "/objects?folder=nope"]
            .map(|p| format!("/models/{model}{p}"))
    };
    // Without a role every endpoint answers as for a model that does not exist, to the letter.
    let same = |a: &Resp, b: &Resp| {
        let headers = |r: &Resp| r.headers.iter().filter(|(k, _)| *k != "date").map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>();
        assert_eq!((a.status, a.text(), headers(a)), (b.status, b.text(), headers(b)));
    };
    for (path, unknown) in paths(&model).iter().zip(&paths("m-00000000000000000000000000000000")) {
        let r = api(addr, &token, path).await;
        assert_eq!(code(&r), problem(404, "not-found"), "{path}");
        same(&r, &api(addr, &token, unknown).await);
    }
    assert_eq!(api(addr, &token, "/models").await.json(), json!({ "models": [], "total": 0 }));

    grant(addr, &anna, &model, "bob", "viewer").await;
    let r = api(addr, &token, "/models").await.json();
    assert_eq!((&r["models"][0]["id"], &r["models"][0]["role"]), (&json!(model), &json!("viewer")));
    assert_eq!(api(addr, &token, &paths(&model)[0]).await.status, StatusCode::OK);
    assert_eq!(call(addr, &anna, "DELETE", &format!("/api/models/{model}/grants/bob"), json!(null)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&api(addr, &token, &paths(&model)[0]).await), problem(404, "not-found"));

    // An administrator's token reads every model, until the administrator is none.
    let (_, root) = make_token(addr, &admin).await;
    assert_eq!(api(addr, &root, &paths(&model)[0]).await.json()["role"], "owner");
    server.stop().await;
}

#[tokio::test]
async fn a_token_is_no_session() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (id, token) = make_token(addr, &admin).await;
    let bearer = format!("Bearer {token}");
    for (method, path, body) in [
        ("GET", "/api/me".to_string(), json!(null)),
        ("GET", "/api/me/tokens".into(), json!(null)),
        ("POST", "/api/me/tokens".into(), json!({ "name": "another", "scopes": ["model:read", "model:write"] })),
        ("DELETE", format!("/api/me/tokens/{id}"), json!(null)),
        ("POST", "/api/me/password".into(), json!({ "current": ADMIN.1, "new": "another-password" })),
        ("GET", "/api/users".into(), json!(null)),
        ("POST", "/api/users".into(), json!({ "username": "eve", "password": "eve-password", "admin": true })),
        ("GET", "/api/models".into(), json!(null)),
        ("GET", format!("/api/models/{model}/file"), json!(null)),
        ("PUT", format!("/api/models/{model}/grants/admin"), json!({ "role": "owner" })),
        ("POST", format!("/api/models/{model}/invites"), json!({ "role": "editor" })),
        ("GET", format!("/api/models/{model}/ws"), json!(null)),
    ] {
        let headers = [("authorization", bearer.as_str()), ("content-type", "application/json")];
        let r = http(addr, method, &path, &headers, body.to_string()).await;
        // The WebSocket route wants an upgrade first; a plain request does not get that far.
        let refused = if path.ends_with("/ws") { r.status.is_client_error() } else { r.status == StatusCode::UNAUTHORIZED };
        assert!(refused, "{method} {path}: {}", r.status);
    }
    // Someone who mistakes the token for its id does not get it back in the answer.
    let r = call(addr, &admin, "DELETE", &format!("/api/me/tokens/{token}"), json!(null)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert!(!r.text().contains(&token));
    server.stop().await;
}

/// What the server logs, at the most talkative level.
#[derive(Clone, Default)]
struct Log(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_token_is_never_in_the_log() {
    let log = Log::default();
    let writer = log.clone();
    let everything = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || writer.clone()).finish();
    tracing::subscriber::set_global_default(everything).unwrap();
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (id, token) = make_token_for(addr, &admin, &["model:read", "model:write"]).await;
    let mangled = format!("{}x", &token[..token.len() - 1]);
    for t in [&token, &mangled] {
        let paths =
            ["/models".to_string(), format!("/models/{model}/export?format=csv"), format!("/models/{t}"), format!("/{t}"), format!("/models?token={t}")];
        for path in paths {
            api(addr, t, &path).await;
        }
        let command = json!({ "type": "rename", "id": t, "name": t });
        let body = json!({ "tx": t, "label": t, "commands": [command] }).to_string();
        let headers = [("authorization", &*format!("Bearer {t}")), ("content-type", "application/json")];
        for body in [body, format!("{{\"{t}\"")] {
            let r = http(addr, "POST", &format!("/api/v1/models/{model}/transactions"), &headers, body).await;
            assert!(r.status.is_client_error() && !r.text().contains(t.as_str()), "{}", r.text());
        }
        // The same over MCP, whose library writes down what it gets.
        let headers = [("authorization", &*format!("Bearer {t}")), ("content-type", "application/json"), ("accept", "application/json, text/event-stream")];
        let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_models", "arguments": {} } }).to_string();
        let r = http(addr, "POST", "/mcp", &headers, ask).await;
        assert_eq!(r.status.is_success(), *t == token, "{}", r.text());
        let headers = [("cookie", admin.as_str()), ("origin", "https://evil.example")];
        http(addr, "DELETE", &format!("/api/me/tokens/{t}"), &headers, "").await;
        call(addr, &admin, "DELETE", &format!("/api/me/tokens/{t}"), json!(null)).await;
    }
    assert_eq!(call(addr, &admin, "DELETE", &format!("/api/me/tokens/{id}"), json!(null)).await.status, StatusCode::NO_CONTENT);
    server.stop().await;
    let log = String::from_utf8_lossy(&log.0.lock().unwrap()).to_string();
    assert!(log.contains("/api/me/tokens/{id}") && log.contains("access token created") && log.contains("access token revoked"), "the log was read");
    let secret = &token["beam_pat_".len()..token.len() - 1];
    assert!(!log.contains(secret), "{}", log.lines().find(|l| l.contains(secret)).unwrap_or_default());
}

#[tokio::test]
async fn a_new_password_ends_the_tokens() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let anna_id = http(addr, "GET", "/api/me", &[("cookie", &anna)], "").await.json()["id"].as_str().unwrap().to_string();
    let (_, other) = make_token(addr, &admin).await;
    let (_, first) = make_token(addr, &anna).await;
    // A wrong current password changes nothing.
    let change = |current: &'static str, new: &'static str| call(addr, &anna, "POST", "/api/me/password", json!({ "current": current, "new": new }));
    assert_eq!(change("wrong-password", "second-password").await.status, StatusCode::FORBIDDEN);
    assert_eq!(api(addr, &first, "/models").await.status, StatusCode::OK);
    assert_eq!(change("anna-password", "second-password").await.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&api(addr, &first, "/models").await), problem(401, "invalid-token"));

    let (_, second) = make_token(addr, &anna).await;
    let reset = call(addr, &admin, "POST", &format!("/api/users/{anna_id}/password"), json!({ "password": "third-password" })).await;
    assert_eq!(reset.status, StatusCode::NO_CONTENT);
    assert_eq!(code(&api(addr, &second, "/models").await), problem(401, "invalid-token"));
    assert_eq!(api(addr, &other, "/models").await.status, StatusCode::OK, "someone else's token");
    server.stop().await;
}

// ───────────────────────── limits and other sites ─────────────────────────

#[tokio::test]
async fn requests_are_limited_per_user_and_wrong_tokens_per_address() {
    let (server, _) = start_with(Config { api_requests_per_minute: 5, login_failures_per_ip_per_minute: 3, ..config() }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let (_, token) = make_token(addr, &anna).await;
    let (_, same_user) = make_token(addr, &anna).await;
    for _ in 0..3 {
        assert_eq!(code(&api(addr, "beam_pat_x", "/models").await), problem(401, "invalid-token"));
    }
    let r = api(addr, "beam_pat_x", "/models").await;
    assert_eq!(code(&r), problem(429, "rate-limit"));
    let wait: u64 = r.headers["retry-after"].to_str().unwrap().parse().unwrap();
    assert!((1..=60).contains(&wait));
    // A good token from the same address still works, five times over all tokens of the user.
    for i in 0..5 {
        assert_eq!(api(addr, if i % 2 == 0 { &token } else { &same_user }, "/models").await.status, StatusCode::OK);
    }
    assert_eq!(code(&api(addr, &same_user, "/models").await), problem(429, "rate-limit"));
    let (_, other) = make_token(addr, &admin).await;
    assert_eq!(api(addr, &other, "/models").await.status, StatusCode::OK);
    // The web app is not affected.
    assert_eq!(http(addr, "GET", "/api/models", &[("cookie", &anna)], "").await.status, StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn other_sites_get_nothing_through_a_browser() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let (_, token) = make_token(addr, &admin).await;
    let evil = ("origin", "https://evil.example");
    // The cookie of a visitor is worth nothing here, and no answer allows another site to read it.
    let r = http(addr, "GET", "/api/v1/models", &[evil, ("cookie", &admin)], "").await;
    assert_eq!(code(&r), problem(401, "missing-token"));
    let preflight = [evil, ("access-control-request-method", "GET"), ("access-control-request-headers", "authorization")];
    let options = http(addr, "OPTIONS", "/api/v1/models", &preflight, "").await;
    assert_eq!(code(&options), problem(405, "method-not-allowed"));
    let with_token = http(addr, "GET", "/api/v1/models", &[evil, ("authorization", &format!("Bearer {token}"))], "").await;
    for r in [&r, &options, &with_token] {
        assert!(!r.headers.keys().any(|k| k.as_str().starts_with("access-control")));
        assert_eq!(r.headers["cache-control"], "no-store");
    }
    // Making a token from another site's page is refused as every change is.
    let r = http(addr, "POST", "/api/me/tokens", &[evil, ("cookie", &admin), ("content-type", "application/json")], r#"{"name":"x"}"#).await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::FORBIDDEN, Some("origin")));
    server.stop().await;
}

// ───────────────────────── reads ─────────────────────────

#[tokio::test]
async fn a_model_can_be_read_piece_by_piece() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (_, token) = make_token(addr, &admin).await;
    let get = |path: String| {
        let token = token.clone();
        async move { api(addr, &token, &format!("/models/{}", path)).await }
    };
    let info = get(model.clone()).await.json();
    assert_eq!((&info["name"], &info["version"], &info["elements"]), (&json!("Shared"), &json!(0), &json!(13)));

    // All objects over pages, each once.
    let mut ids = BTreeSet::new();
    let mut path = format!("{model}/objects?limit=7");
    let total = loop {
        let page = get(path).await.json();
        let list = page["objects"].as_array().unwrap();
        assert!(list.len() <= 7);
        assert!(list.iter().all(|o| ids.insert(o["id"].as_str().unwrap().to_string())));
        let Some(next) = page["next"].as_str() else { break page["total"].as_u64().unwrap() };
        path = format!("{model}/objects?limit=7&cursor={next}");
    };
    let sum = ["elements", "relationships", "views"].iter().map(|k| info[k].as_u64().unwrap()).sum::<u64>();
    assert_eq!((ids.len() as u64, total), (sum, sum));

    // Filters: text, groups, a type in any spelling, a folder.
    let found = get(format!("{model}/objects?q=CUSTOMER&type=businessactor")).await.json();
    let customer = found["objects"][0].clone();
    assert_eq!((&customer["name"], &customer["type"]), (&json!("Customer"), &json!("BusinessActor")));
    assert_eq!(get(format!("{model}/objects?type=element")).await.json()["total"], info["elements"]);
    assert_eq!(get(format!("{model}/objects?type=view")).await.json()["total"], info["views"]);
    let relationships = get(format!("{model}/objects?type=relationship")).await.json();
    assert!(relationships["objects"].as_array().unwrap().iter().all(|r| r["source"]["id"].is_string() && r["target"]["name"].is_string()));
    let business = info["folders"].as_array().unwrap().iter().find(|f| f["name"] == "Business").unwrap()["id"].as_str().unwrap();
    let in_folder = get(format!("{model}/objects?folder={business}")).await.json();
    assert!(in_folder["total"].as_u64().unwrap() > 0 && in_folder["total"] != json!(total));

    let customer_id = customer["id"].as_str().unwrap();
    let one = get(format!("{model}/objects/{customer_id}")).await.json();
    assert_eq!((&one["category"], &one["path"][0]), (&json!("element"), &json!("Business")));
    assert_eq!(one["relationships"].as_array().unwrap().len() as u64, one["total"].as_u64().unwrap());
    let view_id = one["views"][0]["id"].as_str().unwrap();
    let view = get(format!("{model}/views/{view_id}")).await.json();
    assert!(view["figures"].as_array().unwrap().iter().any(|f| f["element"]["id"] == customer_id));
    let all = view["figures"].as_array().unwrap().len() + view["connections"].as_array().unwrap().len();
    assert_eq!(view["total"], json!(all));

    // Exports are the files the core writes.
    let original = archimate_core::archive::load(BASIC.as_bytes()).unwrap();
    let file = get(format!("{model}/export?format=archimate")).await;
    assert_eq!(file.headers["x-beam-version"], "0");
    assert_eq!(file.headers["content-disposition"], "attachment; filename=\"Shared.archimate\"");
    let back = archimate_core::archive::load(&file.body).unwrap();
    assert_eq!(archimate_core::to_archimate_xml(&back), archimate_core::to_archimate_xml(&original));
    let oef = get(format!("{model}/export?format=oef")).await;
    assert_eq!(oef.headers["content-type"], "application/xml");
    assert!(oef.text().contains("http://www.opengroup.org/xsd/archimate/3.0/") && oef.text().contains("Customer"));
    let csv = get(format!("{model}/export?format=csv")).await;
    assert_eq!((csv.headers["content-type"].to_str().unwrap(), &csv.body[..2]), ("application/zip", &b"PK"[..]));
    assert!(["elements.csv", "relations.csv", "properties.csv"].iter().all(|n| csv.body.windows(n.len()).any(|w| w == n.as_bytes())));

    // What is wrong is said without repeating it.
    for (path, expected) in [
        (format!("{model}/objects?type=Aktor%3Cb%3E"), problem(400, "invalid-parameter")),
        (format!("{model}/objects?{token}=1"), problem(400, "invalid-parameter")),
        (format!("{model}/objects?limit=0"), problem(400, "invalid-parameter")),
        (format!("{model}/objects?limit=501"), problem(400, "invalid-parameter")),
        (format!("{model}/objects?limit=1&limit=2"), problem(400, "invalid-parameter")),
        (format!("{model}/objects?cursor=abc"), problem(400, "invalid-parameter")),
        (format!("{model}/objects?cursor=9-0"), problem(409, "stale-cursor")),
        (format!("{model}/objects?folder={customer_id}"), problem(404, "not-found")),
        (format!("{model}/objects/{token}"), problem(404, "not-found")),
        (format!("{model}/objects/%FF"), problem(404, "not-found")),
        (format!("{model}/views/{customer_id}"), problem(404, "not-found")),
        (format!("{model}/export"), problem(400, "invalid-parameter")),
        (format!("{model}/export?format=svg"), problem(400, "invalid-parameter")),
        (format!("{model}/transactions?since=-1"), problem(400, "invalid-parameter")),
        (format!("{model}/transactions?since=1"), problem(409, "unknown-version")),
        (format!("{model}/nothing"), problem(404, "not-found")),
        (format!("../{token}"), problem(404, "not-found")),
    ] {
        let r = get(path.clone()).await;
        assert_eq!(code(&r), expected, "{path}");
        assert!(!r.text().contains(&token) && !r.text().contains("Aktor"), "{}", r.text());
    }
    server.stop().await;
}

#[tokio::test]
async fn reads_see_the_live_model_and_changes_since_a_version() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (_, token) = make_token(addr, &admin).await;
    let get = |path: &str| {
        let (token, path) = (token.clone(), format!("/models/{model}/{path}"));
        async move { api(addr, &token, &path).await }
    };
    let next = get("objects?limit=1").await.json()["next"].as_str().unwrap().to_string();
    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    for i in 0..5 {
        rename(&mut ws, &format!("tx-{i}"), i, &customer, &format!("Client {}", i + 1)).await;
    }
    // Not yet in a snapshot, but here: the reads come from the model people edit.
    let one = get(&format!("objects/{customer}")).await.json();
    assert_eq!((&one["name"], &one["version"]), (&json!("Client 5"), &json!(5)));
    assert_eq!(code(&get(&format!("objects?cursor={next}")).await), problem(409, "stale-cursor"));

    let (mut since, mut seen, mut position) = (0, Vec::new(), Value::Null);
    loop {
        let r = get(&format!("transactions?since={since}&limit=2")).await.json();
        for t in r["transactions"].as_array().unwrap() {
            assert_eq!((&t["author"]["name"], &t["kind"]), (&json!(ADMIN.0), &json!("do")));
            assert!(!t["ops"].as_array().unwrap().is_empty());
            position = t["position"].clone();
            seen.push((t["version"].as_u64().unwrap(), t["id"].as_str().unwrap().to_string()));
        }
        since = r["next"].as_u64().unwrap();
        if r["more"] == json!(false) {
            break;
        }
    }
    assert_eq!(seen, (0..5).map(|i| (i + 1, format!("tx-{i}"))).collect::<Vec<_>>());
    let idle = get("transactions?since=5").await.json();
    assert_eq!(idle, json!({ "transactions": [], "next": 5, "position": position, "more": false, "version": 5 }));
    server.stop().await;
}

#[tokio::test]
async fn the_list_of_models_has_pages() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    for _ in 0..3 {
        upload(addr, &admin, BASIC).await;
    }
    let (_, token) = make_token(addr, &admin).await;
    let first = api(addr, &token, "/models?limit=2").await.json();
    assert_eq!((first["models"].as_array().unwrap().len(), &first["total"]), (2, &json!(3)));
    let last = api(addr, &token, &format!("/models?limit=2&cursor={}", first["next"].as_str().unwrap())).await.json();
    assert_eq!((last["models"].as_array().unwrap().len(), last.get("next")), (1, None));
    assert!(!first["models"].as_array().unwrap().contains(&last["models"][0]));
    assert_eq!(code(&api(addr, &token, "/models?cursor=m-gone").await), problem(409, "stale-cursor"));
    server.stop().await;
}

// ───────────────────────── the OpenAPI document ─────────────────────────

/// Does `value` fit `schema`, and is every field of it described? (The part of JSON Schema the document uses.)
fn check(doc: &Value, schema: &Value, value: &Value, at: &str) {
    if let Some(name) = schema["$ref"].as_str() {
        return check(doc, doc.pointer(&name[1..]).unwrap_or_else(|| panic!("{name} is missing")), value, at);
    }
    let fits = match schema["type"].as_str() {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("integer") => value.is_i64() || value.is_u64(),
        Some("boolean") => value.is_boolean(),
        None => true,
        Some(other) => panic!("{at}: this test does not know the type {other}"),
    };
    assert!(fits, "{at}: {value} is no {}", schema["type"]);
    if let Some(allowed) = schema["enum"].as_array() {
        assert!(allowed.contains(value), "{at}: {value} is not one of {allowed:?}");
    }
    if let (Some(properties), Some(fields)) = (schema["properties"].as_object(), value.as_object()) {
        for (name, field) in fields {
            check(doc, properties.get(name).unwrap_or_else(|| panic!("{at}.{name} is not described")), field, &format!("{at}.{name}"));
        }
        for name in schema["required"].as_array().into_iter().flatten() {
            assert!(fields.contains_key(name.as_str().unwrap()), "{at}: {name} is missing");
        }
    }
    if schema.get("additionalProperties").is_some() {
        value.as_object().into_iter().flatten().for_each(|(name, v)| check(doc, &schema["additionalProperties"], v, &format!("{at}.{name}")));
    }
    for item in value.as_array().into_iter().flatten() {
        check(doc, &schema["items"], item, &format!("{at}[]"));
    }
}

#[tokio::test]
async fn the_openapi_document_describes_the_real_routes_and_answers() {
    let (server, _) = start_with(Config { api_requests_per_minute: u32::MAX, ..config() }).await;
    let addr = server.addr;
    let doc = http(addr, "GET", &format!("/api/v1{DOCUMENT}"), &[], "").await.json();
    assert_eq!((&doc["openapi"], &doc["servers"][0]["url"]), (&json!("3.1.0"), &json!("/api/v1")));

    // The same paths with the same query parameters, and the same error codes. One path takes a POST.
    let mut described = BTreeMap::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        let methods: Vec<&String> = item.as_object().unwrap().keys().collect();
        assert_eq!(methods, if path.ends_with("/transactions") { vec!["get", "post"] } else { vec!["get"] }, "{path}");
        let parameters = item["get"]["parameters"].as_array().cloned().unwrap_or_default();
        let named = |place: &str| parameters.iter().filter(|p| p["in"] == place).map(|p| p["name"].as_str().unwrap().to_string()).collect::<BTreeSet<_>>();
        let in_path = path.split('/').filter_map(|s| s.strip_prefix('{')?.strip_suffix('}')).map(String::from).collect();
        assert_eq!(named("path"), in_path, "{path}");
        described.insert(path.clone(), named("query"));
    }
    let real: BTreeMap<_, _> = endpoints().iter().map(|(p, names, _)| (p.to_string(), names.iter().map(|n| n.to_string()).collect::<BTreeSet<_>>())).collect();
    assert_eq!(described, real);
    let codes: Vec<&str> = CODES.iter().map(|(code, ..)| *code).collect();
    assert_eq!(doc["components"]["schemas"]["Problem"]["properties"]["code"]["enum"], json!(codes));
    let guide = include_str!("../../../docs/api.md");
    for (code, status, _) in CODES {
        assert!(guide.contains(&format!("### {code}\n")), "docs/api.md explains {code}, where the problem's type links to");
        // 405 is no answer of an operation.
        let responses = &doc["components"]["responses"][status.to_string()];
        assert!(*status == 405 || responses["description"].as_str().unwrap().contains(code), "{code}");
    }

    let commands: Vec<&str> = COMMANDS.iter().map(|c| c.split(' ').next().unwrap()).collect();
    assert_eq!(doc["components"]["schemas"]["Command"]["properties"]["type"]["enum"], json!(commands));
    assert!(
        COMMANDS.iter().all(|c| guide.contains(&format!(
            "
{c}
"
        ))),
        "docs/api.md lists the commands with their fields"
    );

    // Real answers to every operation, on models with figures of every kind and with a history.
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let (_, token) = make_token_for(addr, &admin, &["model:read", "model:write"]).await;
    let mut checked = BTreeSet::new();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected");
    let mut files: Vec<Vec<u8>> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "archimate"))
        .map(|p| std::fs::read(p).unwrap())
        .filter(|f| f.len() < 60_000)
        .take(12)
        .collect();
    files.push(BASIC.as_bytes().to_vec());
    for file in files {
        let r = http(addr, "POST", "/api/models", &[("cookie", &admin), ("origin", &origin(addr))], file).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
        let model = r.json()["id"].as_str().unwrap().to_string();
        let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
        rename(&mut ws, "tx-1", 0, &snapshot_model(&state).1.common.id, "Renamed").await;
        drop(ws);
        let listed = api(addr, &token, &format!("/models/{model}/objects?limit=500")).await.json();
        let ids = |view: bool| -> Vec<String> {
            let all = listed["objects"].as_array().unwrap().iter().filter(|o| (o["type"] == "view") == view);
            all.map(|o| o["id"].as_str().unwrap().to_string()).take(40).collect()
        };
        for (path, item) in doc["paths"].as_object().unwrap() {
            let operation = &item["get"];
            // Every parameter that has an example, alone and with the required ones.
            let parameters = operation["parameters"].as_array().cloned().unwrap_or_default();
            let example = |p: &Value| format!("{}={}", p["name"].as_str().unwrap(), p["example"].as_str().map_or(p["example"].to_string(), String::from));
            let required: Vec<String> = parameters.iter().filter(|p| p["in"] == "query" && p["required"] == true).map(example).collect();
            let mut queries = vec![required.join("&")];
            let optional = parameters.iter().filter(|p| p["in"] == "query" && p["required"] != true && p.get("example").is_some());
            queries.extend(optional.map(|p| [required.clone(), vec![example(p)]].concat().join("&")));
            let objects = if path.contains("{view}") { ids(true) } else { [ids(false), ids(true)].concat() };
            let objects = if path.contains("{object}") || path.contains("{view}") { objects } else { vec![String::new()] };
            for (object, query) in objects.iter().flat_map(|o| queries.iter().map(move |q| (o, q))) {
                let path = path.replace("{model}", &model).replace("{object}", object).replace("{view}", object);
                if operation["operationId"] == "streamEvents" {
                    if query.is_empty() {
                        continue;
                    }
                    let headers = [("authorization", &*format!("Bearer {token}"))];
                    let (kind, text) = stream_until(addr, &format!("/api/v1{path}?{query}"), &headers, "}\n\n").await;
                    assert!(operation["responses"]["200"]["content"].get(&kind).is_some(), "{path}: {kind} is not described");
                    let data = text.lines().find_map(|l| l.strip_prefix("data: ")).unwrap();
                    check(&doc, &json!({ "$ref": "#/components/schemas/Transaction" }), &serde_json::from_str(data).unwrap(), &path);
                    checked.insert("streamEvents".to_string());
                    continue;
                }
                let r = api(addr, &token, &format!("{path}?{query}")).await;
                assert_eq!(r.status, StatusCode::OK, "{path}?{query}: {}", r.text());
                let content = operation["responses"]["200"]["content"].as_object().unwrap();
                let kind = r.headers["content-type"].to_str().unwrap();
                let media = content.get(kind).unwrap_or_else(|| panic!("{path}: {kind} is not described"));
                if kind == "application/json" {
                    check(&doc, &media["schema"], &r.json(), &path);
                }
                checked.insert(operation["operationId"].as_str().unwrap().to_string());
            }
        }
    }
    assert_eq!(checked.len(), real.len());

    // The change: the examples of the document are carried out, and their answers fit.
    let model = upload(addr, &admin, BASIC).await;
    let operation = &doc["paths"]["/models/{model}/transactions"]["post"];
    let content = &operation["requestBody"]["content"]["application/json"];
    let answers = operation["responses"]["200"]["content"]["application/json"]["schema"]["oneOf"].as_array().unwrap();
    let headers = [("authorization", &*format!("Bearer {token}")), ("content-type", "application/json")];
    let path = format!("/api/v1/models/{model}/transactions");
    let examples = content["examples"].as_object().unwrap();
    assert_eq!(examples.len(), answers.len());
    for example in examples.values() {
        let body = &example["value"];
        check(&doc, &content["schema"], body, "request");
        let r = http(addr, "POST", &path, &headers, body.to_string()).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        check(&doc, &answers[usize::from(body["dryRun"] == true)], &r.json(), "change");
    }
    let bad = json!({ "tx": "bad", "label": "Bad", "base": 0, "strict": false, "commands": [{ "type": "rename", "id": "x", "name": "y" }] });
    for body in [bad, json!({ "tx": "old", "label": "Old", "base": 0, "commands": [{}] })] {
        let r = http(addr, "POST", &path, &headers, body.to_string()).await;
        assert!(r.status.is_client_error());
        check(&doc, &json!({ "$ref": "#/components/schemas/Problem" }), &r.json(), "problem");
    }
    // The problems of reading, too.
    let r = api(addr, "", "/models").await;
    check(&doc, &json!({ "$ref": "#/components/schemas/Problem" }), &r.json(), "problem");
    server.stop().await;
}
