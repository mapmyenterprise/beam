//! Changing models over the public REST API (story 65, step 2), against the real server.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use archimate_core::batch::MAX_COMMANDS;
use archimate_core::edit::{Command, TxKind};
use archimate_core::sync::{ClientMsg, ServerMsg, SyncClient};
use archimate_core::{to_archimate_xml, Model};
use beam_server::store::Store;
use beam_server::{Config, StoreKind};
use common::*;
use hyper::StatusCode;
use serde_json::{json, Value};

async fn post(addr: SocketAddr, token: &str, model: &str, body: &Value) -> Resp {
    let headers = [("authorization", &*format!("Bearer {token}")), ("content-type", "application/json; charset=utf-8")];
    http(addr, "POST", &format!("/api/v1/models/{model}/transactions"), &headers, body.to_string()).await
}

fn actor(tx: &str, name: &str) -> Value {
    json!({ "tx": tx, "label": format!("Add {name}"), "commands": [{ "type": "createConcept", "ref": "a", "kind": "BusinessActor", "name": name }] })
}

async fn version(addr: SocketAddr, token: &str, model: &str) -> u64 {
    api(addr, token, &format!("/models/{model}")).await.json()["version"].as_u64().unwrap()
}

/// The model as the server has it.
async fn current(addr: SocketAddr, token: &str, model: &str) -> Model {
    let r = api(addr, token, &format!("/models/{model}/export?format=archimate")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    archimate_core::archive::load(&r.body).unwrap()
}

struct Setup {
    server: beam_server::Running,
    store: Arc<beam_server::store::MemoryStore>,
    admin: String,
    anna: String,
    model: String,
    /// Anna's, she is an editor.
    token: String,
}

async fn setup(config: Config) -> Setup {
    let (server, store) = start_with(config).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let model = upload(addr, &admin, BASIC).await;
    grant(addr, &admin, &model, "anna", "editor").await;
    let token = make_token_for(addr, &anna, &["model:read", "model:write"]).await.1;
    Setup { server, store, admin, anna, model, token }
}

#[tokio::test]
async fn a_change_is_one_transaction_seen_by_everyone_and_undone_by_its_author() {
    let Setup { server, store, admin, anna, model, token } = setup(config()).await;
    let addr = server.addr;
    let (mut bob, _, state) = joined(addr, &model, &admin, None).await;
    let start = snapshot_model(&state).1;
    let (customer, view) = (element(&start, "Customer"), start.diagrams().next().unwrap().common.id.clone());
    let body = json!({
        "tx": "crm-2026-12-24",
        "label": " Import from the CRM ",
        "commands": [
            { "type": "createConcept", "ref": "app", "kind": "ApplicationComponent", "name": "CRM" },
            { "type": "createRelationship", "ref": "serves", "kind": "ServingRelationship", "name": "", "source": "$app", "target": customer },
            { "type": "setProperties", "id": "$app", "properties": [{ "key": "Owner", "value": "$app" }] },
            { "type": "createElement", "ref": "b", "parent": view, "kind": "BusinessActor", "name": "Buyer", "x": 600, "y": 20 },
        ],
    });
    let r = post(addr, &token, &model, &body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let done = r.json();
    assert_eq!((&done["tx"], &done["version"], &done["label"]), (&json!("crm-2026-12-24"), &json!(1), &json!("Import from the CRM")));
    let keys: Vec<&String> = done["created"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["app", "b", "b.figure", "serves"]);

    // The other person sees it at once, as one change by Anna.
    let ServerMsg::Applied { applied } = recv(&mut bob).await else { panic!("no change arrived") };
    let anna_id = store.user_by_name("anna").unwrap().unwrap().id;
    assert_eq!((applied.version, applied.author.as_str(), applied.label.as_str(), applied.kind), (1, &*anna_id, "Import from the CRM", TxKind::Replace));
    let log = api(addr, &token, &format!("/models/{model}/transactions?since=0")).await.json();
    assert_eq!(log["transactions"].as_array().unwrap().len(), 1);
    assert_eq!((&log["transactions"][0]["id"], &log["transactions"][0]["author"]["id"]), (&json!("crm-2026-12-24"), &json!(anna_id)));
    let app = api(addr, &token, &format!("/models/{model}/objects/{}", done["created"]["app"].as_str().unwrap())).await.json();
    assert_eq!((&app["name"], &app["properties"][0]["value"]), (&json!("CRM"), &json!("$app")), "a value is a text, not a reference");
    assert_eq!(app["relationships"][0]["other"]["id"], json!(customer));

    // Bob cannot undo it, Anna can, in a browser that was not there when it happened: everything is as before.
    send(&mut bob, &ClientMsg::Undo { tx: "tx-no".into(), base: 1, of: 1 }).await;
    assert!(matches!(recv(&mut bob).await, ServerMsg::Reject { .. }));
    let (mut a, _, _) = joined(addr, &model, &anna, None).await;
    send(&mut a, &ClientMsg::Undo { tx: "tx-undo".into(), base: 1, of: 1 }).await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { applied } if applied.version == 2));
    assert_eq!(to_archimate_xml(&current(addr, &token, &model).await), to_archimate_xml(&start));
    server.stop().await;
}

/// The browser of the token's user follows along and undoes the change from the History tab.
#[tokio::test]
async fn the_users_own_client_undoes_it_as_a_whole() {
    let Setup { server, model, anna, token, admin, .. } = setup(config()).await;
    let addr = server.addr;
    let (mut ws, you, state) = joined(addr, &model, &anna, None).await;
    let mut editor = archimate_core::edit::Editor::new(archimate_core::from_archimate_xml(BASIC).unwrap(), 3);
    let mut client = SyncClient::new(&mut editor, 4, None);
    client.join(&model);
    client.receive(&mut editor, you);
    client.receive(&mut editor, state);
    let start = to_archimate_xml(editor.model());
    let customer = element(editor.model(), "Customer");

    assert_eq!(post(addr, &token, &model, &actor("one", "New")).await.status, StatusCode::OK);
    client.receive(&mut editor, recv(&mut ws).await);
    let entry = |editor: &archimate_core::edit::Editor, id: &str| editor.object_history(id)[0].clone();
    let new = element(editor.model(), "New");
    assert!(entry(&editor, &new).undoable);
    assert_eq!(client.history(&editor).undo, None, "Ctrl+Z does not take back what a program did meanwhile");

    assert_eq!(client.undo_version(&mut editor, 1).as_deref(), Some("Add New"));
    let report = client.flush(&mut editor);
    assert_eq!(client.undo_version(&mut editor, 1), None, "it is undone");
    for msg in report.send {
        send(&mut ws, &serde_json::from_str(&msg).unwrap()).await;
    }
    client.receive(&mut editor, recv(&mut ws).await);
    assert_eq!(client.state().pending, 0);
    assert_eq!((to_archimate_xml(editor.model()), to_archimate_xml(&current(addr, &token, &model).await)), (start.clone(), start));

    // Someone else's change is not Anna's to undo.
    let root = make_token_for(addr, &admin, &["model:read", "model:write"]).await.1;
    let rename = json!({ "tx": "two", "label": "Rename", "commands": [{ "type": "rename", "id": customer, "name": "Client" }] });
    assert_eq!(post(addr, &root, &model, &rename).await.status, StatusCode::OK);
    client.receive(&mut editor, recv(&mut ws).await);
    assert!(!entry(&editor, &customer).undoable);
    assert_eq!(client.undo_version(&mut editor, 3), None);
    server.stop().await;
}

#[tokio::test]
async fn a_repeated_request_changes_nothing_twice_also_after_a_restart() {
    let mut kinds = vec![StoreKind::File];
    if cfg!(feature = "sqlite-system") {
        kinds.push(StoreKind::Sqlite);
    }
    for kind in kinds {
        let dir = std::env::temp_dir().join(format!("beam-v1-{}-{}", std::process::id(), beam_server::auth::random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        // A snapshot after every change: nothing is replayed after the restart.
        let config = Config { store: kind, data_dir: dir.clone(), snapshot_every: 1, ..config() };
        let first = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let addr = first.addr;
        let admin = login(addr, ADMIN.0, ADMIN.1).await;
        let model = upload(addr, &admin, BASIC).await;
        let token = make_token_for(addr, &admin, &["model:write", "model:read"]).await.1;
        let answer = post(addr, &token, &model, &actor("nightly", "New")).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        let id = answer.json()["created"]["a"].as_str().unwrap().to_string();
        // Something happens in between, and the answer is still the one to the request.
        let rename = json!({ "tx": "rename", "label": "Rename", "commands": [{ "type": "rename", "id": id, "name": "Newer" }] });
        assert_eq!(post(addr, &token, &model, &rename).await.json()["version"], 2);
        assert_eq!(post(addr, &token, &model, &actor("nightly", "New")).await.text(), answer.text(), "{kind:?}");
        // A strict one, too: that the model moved on since is its own doing.
        let mut strict = actor("nightly", "New");
        strict["base"] = json!(0);
        assert_eq!(post(addr, &token, &model, &strict).await.text(), answer.text());
        first.stop().await;

        let second = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let addr = second.addr;
        assert_eq!(post(addr, &token, &model, &actor("nightly", "New")).await.text(), answer.text(), "{kind:?}");
        assert_eq!(code(&post(addr, &token, &model, &actor("nightly", "Other")).await), problem(409, "tx-reused"));
        assert_eq!(version(addr, &token, &model).await, 2, "{kind:?}");
        // Somebody else with the same tx does not get this answer.
        let admin = login(addr, ADMIN.0, ADMIN.1).await;
        let bob = user(addr, &admin, "bob").await;
        grant(addr, &admin, &model, "bob", "editor").await;
        let other = make_token_for(addr, &bob, &["model:read", "model:write"]).await.1;
        assert_eq!(code(&post(addr, &other, &model, &actor("nightly", "New")).await), problem(409, "tx-reused"));
        second.stop().await;
        std::fs::remove_dir_all(dir).ok();
    }
}

#[tokio::test]
async fn programs_and_people_write_at_the_same_time() {
    let Setup { server, model, admin, token, .. } = setup(config()).await;
    let addr = server.addr;
    let root = make_token_for(addr, &admin, &["model:read", "model:write"]).await.1;
    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    let mut requests = Vec::new();
    for i in 0..8 {
        for token in [&token, &root] {
            // Each program sends everything twice, as after a lost answer.
            for _ in 0..2 {
                let (token, model) = (token.clone(), model.clone());
                let name = format!("{}-{i}", &token[10..20]);
                requests.push(tokio::spawn(async move { (name.clone(), post(addr, &token, &model, &actor(&name, &name)).await) }));
            }
        }
    }
    for i in 0..5 {
        let command = Box::new(Command::Rename { id: customer.clone(), name: format!("Client {i}") });
        send(&mut ws, &ClientMsg::Submit { tx: format!("tx-{i}"), base: 0, ids: None, command }).await;
    }
    let mut versions = std::collections::BTreeMap::new();
    for r in requests {
        let (name, r) = r.await.unwrap();
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        assert_eq!(*versions.entry(name).or_insert(r.text()), r.text(), "the same request, the same answer");
    }
    // Sixteen changes by programs, five by hand; the person saw each once and in order.
    for expected in 1..=21 {
        let (ServerMsg::Applied { applied } | ServerMsg::Ack { applied }) = recv(&mut ws).await else { panic!() };
        assert_eq!(applied.version, expected);
    }
    let now = current(addr, &token, &model).await;
    assert_eq!(version(addr, &token, &model).await, 21);
    for name in versions.keys() {
        assert_eq!(now.elements().filter(|e| e.common.name.as_ref() == Some(name)).count(), 1);
    }
    element(&now, "Client 4");
    server.stop().await;
}

#[tokio::test]
async fn base_makes_a_change_wait_for_a_look() {
    let Setup { server, model, token, .. } = setup(config()).await;
    let addr = server.addr;
    let with = |tx: &str, more: Value| {
        let mut body = actor(tx, tx);
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        body
    };
    assert_eq!(post(addr, &token, &model, &with("a", json!({ "base": 0 }))).await.json()["version"], 1);
    for more in [json!({ "base": 0 }), json!({ "base": 0, "strict": true }), json!({ "base": 0, "dryRun": true })] {
        let r = post(addr, &token, &model, &with("b", more)).await;
        assert_eq!((code(&r), &r.json()["version"]), (problem(409, "model-changed"), &json!(1)));
    }
    let ahead = post(addr, &token, &model, &with("b", json!({ "base": 7, "strict": false }))).await;
    assert_eq!((code(&ahead), &ahead.json()["version"]), (problem(409, "unknown-version"), &json!(1)));
    // The refused tx is still free. Relaxed, or without a base: on the model as it is.
    assert_eq!(post(addr, &token, &model, &with("b", json!({ "base": 0, "strict": false }))).await.json()["version"], 2);
    assert_eq!(post(addr, &token, &model, &with("c", json!({}))).await.json()["version"], 3);
    assert_eq!(code(&post(addr, &token, &model, &with("d", json!({ "strict": true }))).await), problem(400, "invalid-body"));
    server.stop().await;
}

#[tokio::test]
async fn a_dry_run_shows_the_change_and_makes_none() {
    let Setup { server, model, token, store, .. } = setup(config()).await;
    let addr = server.addr;
    let start = current(addr, &token, &model).await;
    let customer = element(&start, "Customer");
    let body = json!({ "dryRun": true, "label": "Try", "commands": [
        { "type": "createConcept", "kind": "BusinessActor", "name": "Nobody shows me" },
        { "type": "rename", "id": customer, "name": "Client" },
    ] });
    let r = post(addr, &token, &model, &body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let r = r.json();
    assert_eq!((&r["dryRun"], &r["version"], &r["totalChanges"]), (&json!(true), &json!(0), &json!(2)));
    let changes = r["changes"].as_array().unwrap();
    let renamed = changes.iter().find(|c| c["id"] == json!(customer)).unwrap();
    assert_eq!(renamed["fields"], json!([{ "field": "name", "before": "Customer", "after": "Client" }]));
    assert!(changes.iter().any(|c| c["change"] == "added" && c["name"] == "Nobody shows me"));
    assert!(r["newIssues"].as_array().unwrap().iter().any(|i| i["issue"].as_str().unwrap().contains("Nobody shows me")), "{r}");
    assert_eq!((version(addr, &token, &model).await, store.transactions_after(&model, 0).unwrap().len()), (0, 0));
    assert_eq!(to_archimate_xml(&current(addr, &token, &model).await), to_archimate_xml(&start));
    server.stop().await;
}

#[tokio::test]
async fn who_may_write() {
    let Setup { server, model, token, anna, admin, .. } = setup(config()).await;
    let addr = server.addr;
    // A token that only reads, as all made before there was writing and all made without a word about it.
    let (_, reads) = make_token(addr, &anna).await;
    let r = post(addr, &reads, &model, &actor("x", "X")).await;
    assert_eq!(code(&r), problem(403, "insufficient-scope"));
    assert!(r.headers["www-authenticate"].to_str().unwrap().contains("insufficient_scope"));
    let path = format!("/api/v1/models/{model}/transactions");
    // The owner's cookie is worth nothing here, also from the app's own origin.
    let own = origin(addr);
    let cookie = [("cookie", admin.as_str()), ("origin", own.as_str()), ("content-type", "application/json")];
    assert_eq!(code(&http(addr, "POST", &path, &cookie, actor("x", "X").to_string()).await), problem(401, "missing-token"));
    let preflight = [("origin", "https://evil.example"), ("access-control-request-method", "POST"), ("access-control-request-headers", "authorization")];
    let options = http(addr, "OPTIONS", &path, &preflight, "").await;
    assert_eq!(code(&options), problem(405, "method-not-allowed"));
    assert!(!options.headers.keys().any(|k| k.as_str().starts_with("access-control")));

    // A viewer is told so; without a role the model does not exist, whatever is sent.
    grant(addr, &admin, &model, "anna", "viewer").await;
    for body in [actor("x", "X"), json!({ "dryRun": true, "label": "x", "commands": [] }), json!("nonsense")] {
        assert_eq!(code(&post(addr, &token, &model, &body).await), problem(403, "forbidden"), "{body}");
    }
    call(addr, &admin, "DELETE", &format!("/api/models/{model}/grants/anna"), json!(null)).await;
    for body in [actor("x", "X"), json!("nonsense")] {
        let (r, unknown) = (post(addr, &token, &model, &body).await, post(addr, &token, "m-00000000000000000000000000000000", &body).await);
        assert_eq!(code(&r), problem(404, "not-found"));
        assert_eq!(r.text(), unknown.text());
    }

    // Revoked between two writes.
    grant(addr, &admin, &model, "anna", "editor").await;
    let (id, short) = make_token_for(addr, &anna, &["model:read", "model:write"]).await;
    assert_eq!(post(addr, &short, &model, &actor("one", "One")).await.status, StatusCode::OK);
    assert_eq!(call(addr, &anna, "DELETE", &format!("/api/me/tokens/{id}"), json!(null)).await.status, StatusCode::NO_CONTENT);
    for tx in ["one", "two"] {
        assert_eq!(code(&post(addr, &short, &model, &actor(tx, "One")).await), problem(401, "invalid-token"));
    }
    assert_eq!(version(addr, &token, &model).await, 1);
    // A token that writes and does not read is not made.
    let r = call(addr, &anna, "POST", "/api/me/tokens", json!({ "name": "x", "scopes": ["model:write"] })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    server.stop().await;
}

#[tokio::test]
async fn a_wrong_command_changes_nothing_and_is_named() {
    // More commands in a moment than a user may send.
    let Setup { server, model, token, .. } = setup(Config { submits_per_second: 10_000, ..config() }).await;
    let addr = server.addr;
    let start = current(addr, &token, &model).await;
    let (customer, view) = (element(&start, "Customer"), start.diagrams().next().unwrap().common.id.clone());
    let relationship = start.relationships().next().unwrap().common.id.clone();
    let good = json!({ "type": "createConcept", "ref": "d", "kind": "DataObject", "name": "d" });
    let deep =
        {
            let mut list = vec![json!({ "type": "createGroup", "ref": "g0", "parent": view, "x": 0, "y": 0, "width": 400, "height": 140 })];
            list.extend((1..30).map(
                |i| json!({ "type": "createGroup", "ref": format!("g{i}"), "parent": format!("$g{}", i - 1), "x": 0, "y": 0, "width": 400, "height": 140 }),
            ));
            list
        };
    let cases: Vec<(Vec<Value>, u64, &str)> = vec![
        (vec![json!({ "type": "rename", "id": "id-none", "name": "x" })], 2, "not-found"),
        (vec![json!({ "type": "rename", "id": token, "name": "x" })], 2, "not-found"),
        (vec![json!({ "type": "createRelationship", "kind": "CompositionRelationship", "name": "", "source": customer, "target": "$d" })], 2, "not-allowed"),
        (vec![json!({ "type": "createConcept", "kind": "Actor", "name": "x" })], 2, "unknown-type"),
        (vec![json!({ "type": "rename", "id": "$nothing", "name": "x" })], 2, "malformed"),
        (vec![json!({ "type": "rename", "id": customer, "name": "x", "nam": "y" })], 2, "malformed"),
        (vec![json!({ "type": "rename", "id": customer, "name": ["x"] })], 2, "malformed"),
        // What no Beam sends, or a program may not (story 154): raw data, images, a restore, attributes that break the file.
        (vec![json!({ "type": "applyPatch", "label": "x", "patch": { "ops": [{ "op": "setModelVersion", "version": "9" }], "before": [] } })], 2, "malformed"),
        (vec![json!({ "type": "setAttribute", "id": customer, "key": "a=\"1\" b", "value": "x" })], 2, "malformed"),
        (vec![json!({ "type": "restore", "reverts": 1, "command": { "type": "setPurpose", "text": "x" } })], 2, "malformed"),
        (
            vec![json!({ "type": "changeSpecializations", "specializations": [], "images": [{ "path": "model.xml", "bytes": [1] }], "known": null })],
            2,
            "malformed",
        ),
        (deep.clone(), 22, "invalid-patch"),
    ];
    for (commands, place, reason) in cases {
        let commands: Vec<Value> = [good.clone()].into_iter().chain(commands).chain([json!({ "type": "setPurpose", "text": "after" })]).collect();
        for dry in [true, false] {
            let r = post(addr, &token, &model, &json!({ "tx": "bad", "label": "Bad", "dryRun": dry, "commands": commands })).await;
            assert_eq!(code(&r), problem(422, "invalid-command"), "{}", commands[1]);
            let p = r.json();
            assert_eq!((&p["command"], &p["reason"]), (&json!(place), &json!(reason)), "{p}");
            assert!(p["detail"].as_str().unwrap().starts_with(&format!("Command {place}: ")), "{p}");
            assert!(!r.text().contains(&token), "{p}");
        }
    }
    // Attributes the core does not know, with every command that sets some.
    for key in ["a b", "id", "source", "xmlns:x", "<"] {
        for command in [
            json!({ "type": "setAttributes", "ids": [relationship], "key": key, "value": "x" }),
            json!({ "type": "setAppearance", "ids": [view], "key": key, "value": "x" }),
        ] {
            let r = post(addr, &token, &model, &json!({ "tx": "bad", "label": "Bad", "commands": [command] })).await;
            assert_eq!(code(&r), problem(422, "invalid-command"), "{command}");
        }
    }
    // Together they change nothing.
    let nothing = json!([{ "type": "rename", "id": customer, "name": "x" }, { "type": "rename", "id": customer, "name": "Customer" }]);
    let r = post(addr, &token, &model, &json!({ "tx": "bad", "label": "Bad", "commands": nothing })).await;
    assert_eq!((code(&r), &r.json()["reason"], r.json().get("command")), (problem(422, "invalid-command"), &json!("empty"), None));

    assert_eq!(version(addr, &token, &model).await, 0);
    assert_eq!(to_archimate_xml(&current(addr, &token, &model).await), to_archimate_xml(&start));
    // Text can be anything, and the file stays sound.
    let odd = "\u{0}\u{1}<&\"'\n\u{202E}]]>";
    let r = post(
        addr,
        &token,
        &model,
        &json!({ "tx": "odd", "label": "Odd", "commands": [
            { "type": "rename", "id": customer, "name": odd }, { "type": "addProperty", "id": customer, "key": odd, "value": odd } ] }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    assert!(current(addr, &token, &model).await.elements().any(|e| e.common.id == customer));
    server.stop().await;
}

#[tokio::test]
async fn the_body_is_checked_and_limited() {
    let Setup { server, model, token, .. } = setup(Config { max_message_bytes: 20_000, submits_per_second: 5, ..config() }).await;
    let addr = server.addr;
    let path = format!("/api/v1/models/{model}/transactions");
    let bearer = format!("Bearer {token}");
    let raw = |kind: Option<&'static str>, body: String| {
        let (path, bearer) = (path.clone(), bearer.clone());
        async move {
            let mut headers = vec![("authorization", bearer.as_str())];
            headers.extend(kind.map(|k| ("content-type", k)));
            http(addr, "POST", &path, &headers, body).await
        }
    };
    let good = actor("x", "X").to_string();
    for kind in [None, Some("text/plain"), Some("application/x-www-form-urlencoded"), Some("application/jsonp")] {
        assert_eq!(code(&raw(kind, good.clone()).await), problem(415, "unsupported-media-type"), "{kind:?}");
    }
    let json = Some("application/json");
    let long = "x".repeat(201);
    for body in [
        String::new(),
        "{".into(),
        "[]".into(),
        "[".repeat(10_000),
        format!("{{\"{token}\": 1}}"),
        json!({ "label": "x", "commands": [{ "type": "setPurpose", "text": "x" }] }).to_string(),
        json!({ "tx": "", "label": "x", "commands": [{}] }).to_string(),
        json!({ "tx": "a b", "label": "x", "commands": [{}] }).to_string(),
        json!({ "tx": long, "label": "x", "commands": [{}] }).to_string(),
        json!({ "tx": "x", "label": " ", "commands": [{}] }).to_string(),
        json!({ "tx": "x", "label": "a\nb", "commands": [{}] }).to_string(),
        json!({ "tx": "x", "label": long, "commands": [{}] }).to_string(),
        json!({ "tx": "x", "label": "x", "commands": [] }).to_string(),
        json!({ "tx": "x", "label": "x", "commands": [1] }).to_string(),
        json!({ "tx": "x", "label": "x", "commands": [{}], "base": -1 }).to_string(),
        json!({ "tx": "x", "label": "x", "commands": [{}], "dryrun": true }).to_string(),
    ] {
        let r = raw(json, body.clone()).await;
        assert_eq!(code(&r), problem(400, "invalid-body"), "{}", &body[..body.len().min(80)]);
        assert!(!r.text().contains(&token));
    }
    let many = vec![json!({}); MAX_COMMANDS + 1];
    assert_eq!(code(&raw(json, json!({ "tx": "x", "label": "x", "commands": many }).to_string()).await), problem(413, "too-large"));
    let text = "x".repeat(20_001);
    assert_eq!(
        code(&raw(json, json!({ "tx": "x", "label": "x", "commands": [{ "type": "setPurpose", "text": text }] }).to_string()).await),
        problem(413, "too-large")
    );
    // A short request with a large result: everyone who has the model open would get it.
    let commands: Vec<Value> = (0..100).map(|i| json!({ "type": "createConcept", "kind": "BusinessActor", "name": format!("{i}") })).collect();
    let r = raw(json, json!({ "dryRun": true, "label": "x", "commands": commands }).to_string()).await;
    assert_eq!(code(&r), problem(413, "too-large"));
    assert!(r.json()["detail"].as_str().unwrap().contains("one transaction"));

    // Commands per second as for a connection, over all tokens; a dry run is a read.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let three = |tx: &str| {
        let list: Vec<Value> = (0..3).map(|i| json!({ "type": "createConcept", "kind": "BusinessActor", "name": format!("{tx}{i}") })).collect();
        json!({ "tx": tx, "label": "x", "commands": list })
    };
    let (a, b) = (three("a"), three("b"));
    let first = tokio::join!(post(addr, &token, &model, &a), post(addr, &token, &model, &b));
    let (ok, limited) = if first.0.status == StatusCode::OK { (first.0, first.1) } else { (first.1, first.0) };
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.text());
    assert_eq!((code(&limited), &limited.headers["retry-after"]), (problem(429, "rate-limit"), &"1".parse().unwrap()));
    server.stop().await;
}

/// The size limit holds for programs as for people: at it, only what makes the model smaller goes through.
#[tokio::test]
async fn a_model_at_its_size_limit_only_shrinks() {
    let size = archimate_core::archive::unpacked_size(&archimate_core::from_archimate_xml(BASIC).unwrap());
    let Setup { server, model, token, .. } = setup(Config { max_model_bytes: size + 5_000, ..config() }).await;
    let addr = server.addr;
    let customer = element(&current(addr, &token, &model).await, "Customer");
    let ask = |tx: &str, command: Value| json!({ "tx": tx, "label": tx, "commands": [command] });
    let large = ask("large", json!({ "type": "setDocumentation", "id": customer, "text": "x".repeat(6_000) }));
    assert_eq!(post(addr, &token, &model, &large).await.status, StatusCode::OK, "one change may go over it");
    let more = post(addr, &token, &model, &ask("more", json!({ "type": "rename", "id": customer, "name": "N" }))).await;
    assert_eq!((more.status, more.json()["reason"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("model-too-large")));
    assert_eq!(post(addr, &token, &model, &large).await.status, StatusCode::OK, "the same request again");
    assert_eq!(post(addr, &token, &model, &ask("less", json!({ "type": "deleteModelObjects", "ids": [customer] }))).await.status, StatusCode::OK);
    let again = ask("again", json!({ "type": "createConcept", "kind": "Node", "name": "N" }));
    assert_eq!(post(addr, &token, &model, &again).await.status, StatusCode::OK, "there is room again");
    server.stop().await;
}

#[tokio::test]
async fn a_change_that_cannot_be_stored_did_not_happen() {
    let Setup { server, store, model, token, .. } = setup(config()).await;
    let addr = server.addr;
    assert_eq!(post(addr, &token, &model, &actor("one", "One")).await.status, StatusCode::OK);
    store.set_failing(true);
    let r = post(addr, &token, &model, &actor("two", "Two")).await;
    assert_eq!(code(&r), problem(503, "unavailable"));
    assert!(r.headers.contains_key("retry-after"));
    store.set_failing(false);
    assert_eq!(version(addr, &token, &model).await, 1);
    assert_eq!(post(addr, &token, &model, &actor("two", "Two")).await.json()["version"], 2, "the same request again");
    server.stop().await;
}
