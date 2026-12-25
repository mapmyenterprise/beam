//! Server foundation (backlog 69): health, readiness, the web app, one actor per model loaded on
//! demand and unloaded when idle, graceful shutdown.

mod common;

use std::time::Duration;

use archimate_core::edit::Command;
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::store::Store;
use beam_server::Config;
use common::*;
use hyper::StatusCode;

#[tokio::test]
async fn health_readiness_and_security_headers() {
    let (server, store) = start().await;
    let addr = server.addr;
    let r = http(addr, "GET", "/healthz", &[], "").await;
    assert_eq!((r.status, r.text().as_str()), (StatusCode::OK, "ok"));
    assert_eq!(r.headers["x-content-type-options"], "nosniff");
    assert_eq!(r.headers["x-frame-options"], "DENY");
    for (name, value) in [
        ("content-security-policy", "default-src 'none'"),
        ("content-security-policy", "frame-ancestors 'none'"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
        ("referrer-policy", "same-origin"),
        ("permissions-policy", "camera=()"),
    ] {
        // Errors, both APIs and the health checks alike.
        for path in ["/healthz", "/api/me", "/api/v1/models", "/api/nothing"] {
            let r = http(addr, "GET", path, &[], "").await;
            assert!(r.headers[name].to_str().unwrap().contains(value), "{path}: {name}");
        }
    }
    assert_eq!(http(addr, "GET", "/readyz", &[], "").await.status, StatusCode::OK);
    // Not ready when the store cannot write.
    store.set_failing(true);
    assert_eq!(http(addr, "GET", "/readyz", &[], "").await.status, StatusCode::SERVICE_UNAVAILABLE);
    store.set_failing(false);
    // An unknown API path is a JSON 404, not the web app.
    let r = http(addr, "GET", "/api/nothing", &[], "").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.json()["error"], "not-found");
    server.stop().await;
}

#[tokio::test]
async fn the_web_app_is_served_with_client_routes() {
    let dir = std::env::temp_dir().join(format!("beam-web-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<!doctype html><head><title>Beam</title></head>").unwrap();
    std::fs::write(dir.join("assets/app.js"), "console.log(1)").unwrap();
    let (server, _) = start_with(Config { web_dir: Some(dir.clone()), ..config() }).await;
    let addr = server.addr;
    // The page says that a server sent it (bug 140); without that the app asks for none.
    let marker = r#"<head><meta name="beam-server" content="1">"#;
    assert!(http(addr, "GET", "/index.html", &[], "").await.text().contains(&format!("{marker}<title>")));
    let r = http(addr, "GET", "/", &[], "").await;
    assert!(r.text().contains(&format!("{marker}<title>")), "no <base> at the root");
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.text().contains("<title>Beam</title>"));
    let r = http(addr, "GET", "/assets/app.js", &[], "").await;
    assert_eq!((r.status, r.text().as_str()), (StatusCode::OK, "console.log(1)"));
    assert!(r.headers["content-type"].to_str().unwrap().contains("javascript"));
    // A client-side route gets the app; a missing asset does not.
    let r = http(addr, "GET", "/m/m-123", &[], "").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.text().contains("<title>Beam</title>"));
    assert!(r.text().contains(&format!(r#"{marker}<base href="../"><title>"#)));
    assert!(http(addr, "GET", "/m/m-123/", &[], "").await.text().contains(r#"<base href="../../">"#));
    assert_eq!(http(addr, "GET", "/assets/missing.js", &[], "").await.status, StatusCode::NOT_FOUND);
    assert_eq!(http(addr, "GET", "/healthz", &[], "").await.text(), "ok");
    server.stop().await;
    std::fs::remove_dir_all(dir).ok();
}

/// The policy in the page (for plain web servers) and the header are the same one; the header adds who
/// may frame it. Only the frame of the scripts may evaluate code, and it has no origin.
#[tokio::test]
async fn the_app_has_a_content_security_policy() {
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
    let policy_of = |file: &str| {
        let html = std::fs::read_to_string(web.join(file)).unwrap();
        let start = html.find("http-equiv=\"Content-Security-Policy\"").expect("a policy in the page");
        html[start..].split('"').nth(3).unwrap().to_string()
    };
    let (page, frame) = (policy_of("index.html"), policy_of("public/script-sandbox.html"));
    let dir = std::env::temp_dir().join(format!("beam-web-csp-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    for file in ["index.html", "script-sandbox.html", "assets/worker.js"] {
        std::fs::write(dir.join(file), "<!doctype html><head></head>").unwrap();
    }
    let (server, _) = start_with(Config { web_dir: Some(dir.clone()), ..config() }).await;
    for path in ["/", "/index.html", "/m/m-123", "/assets/worker.js", "/assets/missing.js"] {
        let r = http(server.addr, "GET", path, &[], "").await;
        assert_eq!(r.headers["content-security-policy"], format!("{page}; frame-ancestors 'none'").as_str(), "{path}");
        assert_eq!(r.headers["x-frame-options"], "DENY");
        assert_eq!(r.headers["x-content-type-options"], "nosniff");
    }
    assert!(!page.contains("'unsafe-eval'") && page.contains("script-src 'self' 'wasm-unsafe-eval' 'sha256-"), "{page}");
    let r = http(server.addr, "GET", "/script-sandbox.html", &[], "").await;
    assert_eq!(r.headers["content-security-policy"], "sandbox allow-scripts; frame-ancestors 'self'");
    assert_eq!(r.headers["x-frame-options"], "SAMEORIGIN");
    assert!(frame.starts_with("default-src 'none'; script-src 'sha256-") && !frame.contains("connect-src"), "{frame}");
    server.stop().await;
    std::fs::remove_dir_all(dir).ok();
}

/// Too large a file, or one that unpacks to too large a model: refused with the limit in the answer.
#[tokio::test]
async fn models_over_the_size_limits_are_not_taken() {
    let (server, _) = start_with(Config { max_upload_bytes: 200_000, max_model_bytes: 100_000, ..config() }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let headers = [("cookie", admin.as_str()), ("origin", &origin(addr))];
    let with_image = |bytes: usize| {
        let mut model = archimate_core::from_archimate_xml(BASIC).unwrap();
        model.images.insert("images/a.png".into(), vec![0; bytes]);
        archimate_core::archive::save_with_all_images(&model)
    };
    let r = http(addr, "POST", "/api/models", &headers, vec![b' '; 200_001]).await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too-large")));
    assert_eq!(r.json()["message"], "The file is too large: at most 200000 bytes");
    // Packed small, unpacked large.
    let packed = with_image(100_000);
    assert!(packed.len() < 20_000);
    let r = http(addr, "POST", "/api/models", &headers, packed).await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too-large")));
    assert_eq!(r.json()["message"], "The model is too large: at most 100000 bytes unpacked");
    assert_eq!(http(addr, "POST", "/api/models", &headers, with_image(10_000)).await.status, StatusCode::CREATED);
    // The other bodies are small.
    let r =
        http(addr, "POST", "/api/users", &[("cookie", &admin), ("content-type", "application/json")], format!("{{\"username\":\"{}\"}}", "x".repeat(70_000)))
            .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    server.stop().await;
}

/// The acceptance of story 69: start, open a model, run commands, stop.
#[tokio::test]
async fn start_open_a_model_run_commands_and_stop() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    assert!(!server.app.hub.is_loaded(&model), "loaded on demand only");

    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    assert!(server.app.hub.is_loaded(&model));
    let (version, m) = snapshot_model(&state);
    assert_eq!(version, 0);
    let customer = element(&m, "Customer");
    // The same Command fixtures as the browser (JSON on the wire).
    let commands = [
        Command::Rename { id: customer.clone(), name: "Client".into() },
        Command::CreateConcept { kind: "BusinessRole".into(), name: "Clerk".into(), folder: None },
        Command::SetDocumentation { id: customer.clone(), text: "Buys things".into() },
    ];
    for (i, c) in commands.into_iter().enumerate() {
        send(&mut ws, &archimate_core::sync::ClientMsg::Submit { tx: format!("tx-{i}"), base: i as u64, ids: None, command: Box::new(c) }).await;
        match recv(&mut ws).await {
            ServerMsg::Ack { applied } => assert_eq!(applied.version, i as u64 + 1),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(store.latest_snapshot(&model).unwrap().unwrap().version, 0, "no snapshot before 200 transactions or the last user leaving");

    // Stopping writes the snapshot and tells the connection.
    server.stop().await;
    assert_eq!(recv(&mut ws).await, ServerMsg::Refused { reason: "shutdown".into() });
    assert!(closed(&mut ws).await);
    let snap = store.latest_snapshot(&model).unwrap().unwrap();
    assert_eq!(snap.version, 3);
    let saved = archimate_core::archive::load(&snap.file).unwrap();
    assert_eq!(saved.elements().find(|e| e.common.id == customer).unwrap().common.name.as_deref(), Some("Client"));
    assert_eq!(saved.elements().filter(|e| e.common.name.as_deref() == Some("Clerk")).count(), 1);
}

#[tokio::test]
async fn an_idle_model_is_unloaded_and_loads_again() {
    let (server, store) = start_with(Config { idle_unload_seconds: 1, ..config() }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(
        &mut ws,
        &archimate_core::sync::ClientMsg::Submit {
            tx: "tx-1".into(),
            base: 0,
            ids: None,
            command: Box::new(Command::Rename { id: customer.clone(), name: "Client".into() }),
        },
    )
    .await;
    assert!(matches!(recv(&mut ws).await, ServerMsg::Ack { .. }));
    ws.close(None).await.unwrap();
    drop(ws);
    // The last user left: snapshot at once; unloaded after the idle time.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while server.app.hub.is_loaded(&model) {
        assert!(tokio::time::Instant::now() < deadline, "the model stays loaded");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(store.latest_snapshot(&model).unwrap().unwrap().version, 1);
    // A new join loads it again, with the change.
    let (_ws, _, state) = joined(addr, &model, &admin, None).await;
    let (version, m) = snapshot_model(&state);
    assert_eq!(version, 1);
    assert_eq!(m.elements().find(|e| e.common.id == customer).unwrap().common.name.as_deref(), Some("Client"));
    server.stop().await;
}

#[tokio::test]
async fn the_binary_answers_its_healthcheck() {
    let (server, _) = start().await;
    let exe = env!("CARGO_BIN_EXE_beam-server");
    let url = format!("http://{}/healthz", server.addr);
    let ok = tokio::task::spawn_blocking(move || std::process::Command::new(exe).args(["healthcheck", &url]).status().unwrap()).await.unwrap();
    assert!(ok.success());
    let addr = server.addr;
    server.stop().await;
    let url = format!("http://{addr}/healthz");
    let down = tokio::task::spawn_blocking(move || std::process::Command::new(exe).args(["healthcheck", &url]).output().unwrap()).await.unwrap();
    assert!(!down.status.success());
}

/// An id twice (story 159): an upload is repaired and says so; a model stored like that before is
/// repaired when it is opened, and every client gets the whole model as the server has it.
#[tokio::test]
async fn ids_twice_are_repaired_on_the_server() {
    use beam_server::store::{ModelInfo, Store};
    let damaged = BASIC.replace(" id=\"id-0989a2ff30a24f36b98df5525dcd3111\"", " id=\"id-50a15649314e4be7a303cc1c540020ab\"");
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let headers = [("cookie", admin.as_str()), ("origin", &origin(addr))];
    let answer = http(addr, "POST", "/api/models", &headers, damaged.clone()).await.json();
    assert_eq!(answer["repaired"][0]["name"], "Customer", "{answer}");
    let sound = http(addr, "POST", "/api/models", &headers, BASIC).await.json();
    assert!(sound["repaired"].is_null());
    let uploaded = snapshot_model(&joined(addr, answer["id"].as_str().unwrap(), &admin, None).await.2).1;
    assert!(uploaded.repaired.0.is_empty());

    store.create_model(&ModelInfo { id: "m-old".into(), name: "Old".into(), created: 0, created_by: "x".into() }, "x", damaged.as_bytes(), &[]).unwrap();
    let (mut ws, _, state) = joined(addr, "m-old", &admin, None).await;
    let (version, model) = snapshot_model(&state);
    assert!(version == 0 && model.repaired.0.is_empty());
    let rename = Command::Rename { id: element(&model, "Buyer"), name: "Purchaser".into() };
    send(&mut ws, &ClientMsg::Submit { tx: "tx-1".into(), base: 0, ids: None, command: Box::new(rename) }).await;
    let ServerMsg::Ack { applied } = recv(&mut ws).await else { panic!() };
    // Someone who has the ids of before does not catch up on them.
    let (_, _, state) = joined_after(addr, "m-old", &admin, &applied).await;
    let (version, model) = snapshot_model(&state);
    assert_eq!((version, model.repaired.0.len()), (1, 0));
    element(&model, "Purchaser");
    element(&model, "Customer");
}
