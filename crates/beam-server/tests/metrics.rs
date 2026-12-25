//! Metrics for Prometheus (story 74): on an address of their own, with nothing in them that names anyone.

mod common;

use std::time::{Duration, Instant};

use archimate_core::edit::Command;
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::Config;
use common::*;
use hyper::StatusCode;

fn with_metrics() -> Config {
    Config { metrics_listen: Some("127.0.0.1:0".into()), ..config() }
}

/// The value of a time series, by its name and labels.
fn value(text: &str, series: &str) -> f64 {
    let line = text.lines().find(|l| l.strip_prefix(series).is_some_and(|r| r.starts_with(' '))).unwrap_or_else(|| panic!("no {series} in\n{text}"));
    line.rsplit(' ').next().unwrap().parse().unwrap()
}

fn rename(tx: &str, id: &str) -> ClientMsg {
    ClientMsg::Submit { tx: tx.into(), base: 0, command: Box::new(Command::Rename { id: id.into(), name: tx.into() }), ids: None }
}

#[tokio::test]
async fn off_by_default_and_never_on_the_port_of_the_app() {
    let (server, _) = start().await;
    assert_eq!(server.metrics, None);
    assert_eq!(http(server.addr, "GET", "/metrics", &[], "").await.status, StatusCode::NOT_FOUND);
    server.stop().await;
    let (server, _) = start_with(with_metrics()).await;
    assert_eq!(http(server.addr, "GET", "/metrics", &[], "").await.status, StatusCode::NOT_FOUND);
    // And nothing else is on theirs.
    let metrics = server.metrics.unwrap();
    assert_eq!(http(metrics, "GET", "/metrics", &[], "").await.status, StatusCode::OK);
    assert_eq!(http(metrics, "GET", "/api/me", &[], "").await.status, StatusCode::NOT_FOUND);
    server.stop().await;
}

#[tokio::test]
async fn an_operator_sees_changes_refusals_requests_and_sign_ins_but_nobody() {
    let (server, store) = start_with(with_metrics()).await;
    let (addr, metrics) = (server.addr, server.metrics.unwrap());
    let scrape = || async move { http(metrics, "GET", "/metrics", &[], "").await.text() };
    let before = scrape().await;
    // There before anything happens, for alerts on an increase.
    for series in ["beam_transactions_total", "beam_store_failures_total", "beam_sign_ins_total{result=\"failed\"}", "beam_backup_configured"] {
        assert_eq!(value(&before, series), 0.0);
    }

    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let model = upload(addr, &admin, BASIC).await;
    grant(addr, &admin, &model, "anna", "viewer").await;
    let bad = serde_json::json!({ "username": "secret-typed-as-a-name", "password": "x" });
    call(addr, "", "POST", "/api/login", bad).await;
    http(addr, "GET", "/made-up/by-a-client", &[], "").await;
    http(addr, "BREW", "/api/me", &[], "").await;
    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let (mut viewer, ..) = joined(addr, &model, &anna, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(&mut ws, &rename("t1", &customer)).await;
    send(&mut ws, &rename("t2", "id-of-nothing")).await;
    send(&mut viewer, &rename("t3", &customer)).await;
    // Each has its answer: then it is counted.
    while !matches!(recv(&mut ws).await, ServerMsg::Reject { .. }) {}
    while !matches!(recv(&mut viewer).await, ServerMsg::Reject { .. }) {}
    settled(addr, &admin, &model).await;

    let text = scrape().await;
    assert_eq!(value(&text, "beam_transactions_total"), 1.0);
    assert_eq!((value(&text, "beam_store_seconds_count"), value(&text, "beam_store_seconds_bucket{le=\"+Inf\"}")), (1.0, 1.0));
    assert_eq!(value(&text, "beam_refusals_total{code=\"not-found\"}"), 1.0);
    assert_eq!(value(&text, "beam_refusals_total{code=\"forbidden\"}"), 1.0);
    assert_eq!((value(&text, "beam_connections"), value(&text, "beam_models_loaded")), (2.0, 1.0));
    assert_eq!((value(&text, "beam_sign_ins_total{result=\"ok\"}"), value(&text, "beam_sign_ins_total{result=\"failed\"}")), (2.0, 1.0));
    assert_eq!(value(&text, "beam_http_requests_total{route=\"/api/models/{id}/file\",method=\"GET\",status=\"200\"}"), 1.0);
    assert_eq!(value(&text, "beam_http_requests_total{route=\"/api/login\",method=\"POST\",status=\"401\"}"), 1.0);
    assert_eq!(value(&text, "beam_http_requests_total{route=\"other\",method=\"GET\",status=\"404\"}"), 1.0);
    let anna_id = server.app.store.user_by_name("anna").unwrap().unwrap().id;
    for secret in [&model, &customer, &anna_id, "anna", "Shared", "secret-typed", "made-up", "BREW"] {
        assert!(!text.contains(secret), "{secret} in\n{text}");
    }

    // A failed write is counted, and the connections it costs are gone from the gauge.
    store.set_failing(true);
    send(&mut ws, &rename("t4", &customer)).await;
    assert!(closed(&mut ws).await && closed(&mut viewer).await);
    let start = Instant::now();
    while value(&scrape().await, "beam_connections") != 0.0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let text = scrape().await;
    assert_eq!((value(&text, "beam_store_failures_total"), value(&text, "beam_transactions_total")), (1.0, 1.0));
    server.stop().await;
}

/// The daily backup in the metrics: a good one, and one that cannot be made.
#[cfg(feature = "sqlite-system")]
#[tokio::test]
async fn the_last_backup_and_the_database_are_in_the_metrics() {
    use beam_server::{backup, open_store, spawn, StoreKind};
    let dir = std::env::temp_dir().join(format!("beam-metrics-{}", beam_server::auth::random_hex(4)));
    let run = |backups: std::path::PathBuf| {
        let c = Config { store: StoreKind::Sqlite, data_dir: dir.join("data"), backup_dir: Some(backups), ..with_metrics() };
        async move {
            let server = spawn(c.clone(), open_store(&c).unwrap()).await.unwrap();
            let metrics = server.metrics.unwrap();
            let none = http(metrics, "GET", "/metrics", &[], "").await.text();
            assert_eq!(value(&none, "beam_backup_last_success_timestamp_seconds"), 0.0);
            backup::start_schedule(&server.app);
            let start = Instant::now();
            loop {
                let b = server.app.backups.get();
                if b.last_good.is_some() || b.failure.is_some() {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(60), "no backup");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let text = http(metrics, "GET", "/metrics", &[], "").await.text();
            // The same for an administrator in the app, and nobody else; the server stays ready.
            let status = |cookie: String| async move { http(server.addr, "GET", "/api/status", &[("cookie", &cookie)], "").await };
            assert_eq!(status(String::new()).await.status, StatusCode::UNAUTHORIZED);
            let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
            let status = status(admin).await.json();
            assert_eq!(http(server.addr, "GET", "/readyz", &[], "").await.status, StatusCode::OK);
            server.stop().await;
            (text, status)
        }
    };
    let (text, status) = run(dir.join("backups")).await;
    let backup = &status["backup"];
    assert_eq!((&backup["configured"], &backup["warning"], &backup["failure"]), (&true.into(), &().into(), &().into()), "{status}");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    assert!((now - value(&text, "beam_backup_last_success_timestamp_seconds")).abs() < 60.0);
    assert_eq!((value(&text, "beam_backup_last_attempt_success"), value(&text, "beam_backup_unreadable_models")), (1.0, 0.0));
    assert!(value(&text, "beam_database_bytes") > 0.0 && value(&text, "beam_data_free_bytes") > 0.0);
    // The folder for backups is a file.
    std::fs::write(dir.join("file"), "x").unwrap();
    let (text, status) = run(dir.join("file")).await;
    assert_eq!(status["backup"]["warning"], "failed");
    assert!(status["backup"]["failure"]["message"].as_str().unwrap().contains("file"), "{status}");
    assert_eq!((value(&text, "beam_backup_last_attempt_success"), value(&text, "beam_backup_last_success_timestamp_seconds")), (0.0, 0.0));
    std::fs::remove_dir_all(dir).ok();
}
