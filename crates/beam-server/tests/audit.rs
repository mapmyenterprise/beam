//! The audit log (story 74): what is in it and what is not, who reads it, and what happens when it cannot
//! be written.

mod common;

use std::sync::Arc;

use beam_server::auth::random_hex;
use beam_server::store::{AuditEntry, AuditFilter, Event, FileStore, MemoryStore, Store};
use beam_server::Config;
use common::*;
use hyper::StatusCode;
use serde_json::{json, Value};

/// (event, actor, user) of every entry, oldest first, with names for the ids.
fn entries(log: &Value) -> Vec<(String, String, String)> {
    let name = |v: &Value| v["name"].as_str().unwrap_or("-").to_string();
    let mut out: Vec<_> =
        log["entries"].as_array().unwrap().iter().map(|e| (e["event"].as_str().unwrap().to_string(), name(&e["actor"]), name(&e["user"]))).collect();
    out.reverse();
    out
}

async fn audit(addr: std::net::SocketAddr, cookie: &str, query: &str) -> Value {
    let r = http(addr, "GET", &format!("/api/audit{query}"), &[("cookie", cookie)], "").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    r.json()
}

#[tokio::test]
async fn whatever_changes_access_or_takes_data_out_is_in_it_without_names_addresses_or_secrets() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let anna_id = store.user_by_name("anna").unwrap().unwrap().id;
    let account = format!("/api/users/{anna_id}");
    let model = upload(addr, &admin, BASIC).await;
    let ok = |r: Resp| assert!(r.status.is_success(), "{}", r.text());

    call(addr, "", "POST", "/api/login", json!({ "username": "anna", "password": "typed-wrong-password" })).await;
    call(addr, "", "POST", "/api/login", json!({ "username": "my-secret-in-the-wrong-field", "password": "x" })).await;
    grant(addr, &admin, &model, "anna", "viewer").await;
    grant(addr, &admin, &model, "anna", "viewer").await; // no change, no entry
    ok(call(addr, &admin, "DELETE", &format!("/api/models/{model}/grants/anna"), json!({})).await);
    let invite = call(addr, &admin, "POST", &format!("/api/models/{model}/invites"), json!({ "role": "editor" })).await.json();
    let link = invite["token"].as_str().unwrap().to_string();
    ok(call(addr, &anna, "POST", &format!("/api/models/{model}/invites/accept"), json!({ "token": link })).await);
    let second = call(addr, &admin, "POST", &format!("/api/models/{model}/invites"), json!({ "role": "viewer" })).await.json();
    ok(call(addr, &admin, "DELETE", &format!("/api/models/{model}/invites/{}", second["id"].as_str().unwrap()), json!({})).await);
    let (token_id, token) = make_token(addr, &anna).await;
    ok(http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &anna)], "").await);
    ok(api(addr, &token, &format!("/models/{model}/export?format=csv")).await);
    ok(call(addr, &anna, "DELETE", &format!("/api/me/tokens/{token_id}"), json!({})).await);
    ok(call(addr, &anna, "POST", "/api/me/password", json!({ "current": "anna-password", "new": "another-password" })).await);
    ok(call(addr, &anna, "POST", "/api/logout", json!({})).await);
    ok(call(addr, &admin, "PATCH", &account, json!({ "name": "Anna B", "admin": true, "disabled": true })).await);
    ok(call(addr, &admin, "PATCH", &account, json!({ "admin": false, "disabled": false })).await);
    ok(call(addr, &admin, "POST", &format!("{account}/password"), json!({ "password": "a-third-password" })).await);
    ok(call(addr, &admin, "DELETE", &account, json!({})).await);

    let log = audit(addr, &admin, "").await;
    let former = "Former user #1";
    let expected = [
        ("userCreated", "-", "admin"),
        ("signIn", "admin", "-"),
        ("userCreated", "admin", former),
        ("signIn", former, "-"),
        ("modelCreated", "admin", "-"),
        ("signInFailed", "-", former),
        ("signInFailed", "-", "-"),
        ("roleChanged", "admin", former),
        ("roleChanged", "admin", former),
        ("inviteCreated", "admin", "-"),
        ("inviteAccepted", former, "-"),
        ("inviteCreated", "admin", "-"),
        ("inviteRevoked", "admin", "-"),
        ("tokenCreated", former, "-"),
        ("modelDownloaded", former, "-"),
        ("modelExported", former, "-"),
        ("tokenRevoked", former, "-"),
        ("passwordChanged", former, "-"),
        ("signOut", former, "-"),
        ("userRenamed", "admin", former),
        ("adminGranted", "admin", former),
        ("userDisabled", "admin", former),
        ("adminRevoked", "admin", former),
        ("userEnabled", "admin", former),
        ("passwordReset", "admin", former),
        ("userDeleted", "admin", former),
    ];
    assert_eq!(entries(&log), expected.map(|(e, a, u)| (e.to_string(), a.to_string(), u.to_string())));
    assert_eq!((log["next"].clone(), log["keepDays"].clone()), (Value::Null, json!(365)));
    let detail = |event: &str| log["entries"].as_array().unwrap().iter().rev().find(|e| e["event"] == event).unwrap()["detail"].clone();
    assert_eq!(detail("roleChanged"), json!({ "role": "viewer", "was": "none" }));
    assert_eq!(detail("modelExported"), json!({ "format": "zip", "token": token_id, "version": "0" }));

    // What is stored: ids. Neither what somebody typed nor a name, an address or a secret.
    let stored = store.audit_log(&AuditFilter::default(), 1000).unwrap();
    let stored = serde_json::to_string(&stored).unwrap().to_lowercase();
    for word in ["anna", "typed", "wrong", "password\"", "127.0.0.1", "argon2", "shared", &token, &link, admin.split('=').nth(1).unwrap()] {
        assert!(!stored.contains(word), "{word} in {stored}");
    }
    server.stop().await;
}

#[tokio::test]
async fn an_administrator_filters_pages_and_exports_and_nobody_else_reads() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let (anna_id, admin_id) = (store.user_by_name("anna").unwrap().unwrap().id, store.user_by_name("admin").unwrap().unwrap().id);
    let model = upload(addr, &admin, BASIC).await;
    let other = upload(addr, &admin, BASIC).await;
    grant(addr, &admin, &model, "anna", "viewer").await;
    grant(addr, &admin, &other, "anna", "owner").await;
    call(addr, &admin, "PATCH", &format!("/api/users/{anna_id}"), json!({ "name": "=HYPERLINK(\"x\",\"y\"), \"Anna\"" })).await;

    for path in ["/api/audit", "/api/audit/export"] {
        assert_eq!(http(addr, "GET", path, &[("cookie", &anna)], "").await.status, StatusCode::FORBIDDEN);
        assert_eq!(http(addr, "GET", path, &[], "").await.status, StatusCode::UNAUTHORIZED);
        for wrong in ["?event=everything", "?colour=red", "?from=yesterday"] {
            assert_eq!(http(addr, "GET", &format!("{path}{wrong}"), &[("cookie", &admin)], "").await.status, StatusCode::BAD_REQUEST, "{wrong}");
        }
    }
    let events = |log: Value| entries(&log).into_iter().map(|e| e.0).collect::<Vec<_>>();
    assert_eq!(events(audit(addr, &admin, &format!("?model={model}")).await), ["modelCreated", "roleChanged"]);
    assert_eq!(events(audit(addr, &admin, "?event=signIn,modelCreated").await), ["signIn", "signIn", "modelCreated", "modelCreated"]);
    // Whether she did it or it was done to her.
    assert_eq!(events(audit(addr, &admin, &format!("?user={anna_id}")).await), ["userCreated", "signIn", "roleChanged", "roleChanged", "userRenamed"]);
    // Pages, from the newest; together they are the whole log.
    let all = audit(addr, &admin, "").await;
    let (mut pages, mut before) = (Vec::new(), String::new());
    loop {
        let page = audit(addr, &admin, &format!("?limit=4{before}")).await;
        pages.extend(page["entries"].as_array().unwrap().clone());
        match page["next"].as_u64() {
            Some(next) => before = format!("&before={next}"),
            None => break,
        }
    }
    assert_eq!(&pages, all["entries"].as_array().unwrap());
    let time = pages[3]["time"].as_i64().unwrap();
    let from = audit(addr, &admin, &format!("?from={time}")).await;
    let to = audit(addr, &admin, &format!("?to={time}")).await;
    assert_eq!(from["entries"].as_array().unwrap().len() + to["entries"].as_array().unwrap().len(), pages.len());
    assert!(to["entries"].as_array().unwrap().iter().all(|e| e["time"].as_i64().unwrap() < time));

    let r = http(addr, "GET", &format!("/api/audit/export?model={other}"), &[("cookie", &admin)], "").await;
    assert!(r.headers["content-disposition"].to_str().unwrap().contains(".csv") && r.headers.get("x-beam-more").is_none());
    let text = r.text();
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(lines[0], "seq,time,event,actor,actor name,user,user name,model,model name,\"role\",\"was\"");
    // The name she gave herself is text for a spreadsheet, not a formula.
    assert!(lines[1].contains(&format!("\"{admin_id}\",\"admin\",\"{anna_id}\",\" =HYPERLINK(\"\"x\"\",\"\"y\"\"), \"\"Anna\"\"\"")), "{}", lines[1]);
    let log = audit(addr, &admin, "?limit=1").await;
    assert_eq!((log["entries"][0]["event"].clone(), log["entries"][0]["detail"].clone()), (json!("auditExported"), json!({ "entries": "2" })));
    server.stop().await;
}

/// The store cannot write any more: nothing about access changes unseen, and people still get at their models.
#[tokio::test]
async fn without_the_audit_log_access_does_not_change_and_the_rest_goes_on() {
    let (server, store) = start_with(Config { metrics_listen: Some("127.0.0.1:0".into()), ..config() }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = user(addr, &admin, "anna").await;
    let model = upload(addr, &admin, BASIC).await;
    grant(addr, &admin, &model, "anna", "viewer").await;
    let before = store.audit_log(&AuditFilter::default(), 100).unwrap();
    assert_eq!(server.app.audit.lost(), None);

    store.set_failing(true);
    let anna_id = store.user_by_name("anna").unwrap().unwrap().id;
    let share = format!("/api/models/{model}/grants/anna");
    for (method, path, body) in [
        ("PUT", share.clone(), json!({ "role": "owner" })),
        ("DELETE", share, json!({})),
        ("POST", format!("/api/models/{model}/invites"), json!({ "role": "editor" })),
        ("POST", "/api/users".into(), json!({ "username": "bob", "password": "bob-password" })),
        ("PATCH", format!("/api/users/{anna_id}"), json!({ "admin": true })),
        ("DELETE", format!("/api/users/{anna_id}"), json!({})),
        ("POST", "/api/me/tokens".into(), json!({ "name": "x" })),
    ] {
        assert_eq!(call(addr, &admin, method, &path, body).await.status, StatusCode::INTERNAL_SERVER_ERROR, "{method} {path}");
    }
    assert_eq!((store.users().unwrap().len(), store.grants(&model).unwrap().len(), store.invites(&model).unwrap().len()), (2, 2, 0));
    assert_eq!(store.role(&model, &anna_id).unwrap(), Some(archimate_core::sync::Role::Viewer));
    assert_eq!(server.app.audit.lost(), None, "nothing happened, nothing is missing");

    let again = login(addr, "anna", "anna-password").await;
    assert_eq!(http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &again)], "").await.status, StatusCode::OK);
    let wrong = call(addr, "", "POST", "/api/login", json!({ "username": "anna", "password": "x" })).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(call(addr, &anna, "POST", "/api/logout", json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(store.audit_log(&AuditFilter::default(), 100).unwrap(), before);
    // Noticed: for administrators and as a metric.
    assert!(server.app.audit.lost().is_some());
    let metrics = http(server.metrics.unwrap(), "GET", "/metrics", &[], "").await.text();
    assert!(metrics.contains("\nbeam_audit_failures_total 4\n"), "{metrics}");
    server.stop().await;
}

#[tokio::test]
async fn old_entries_go_and_the_others_stay() {
    let store = Arc::new(MemoryStore::new());
    let day = 86_400_000;
    let aged = |days: i64| {
        let mut e = AuditEntry::now(Event::SignOut, Some("u-1"));
        e.time -= days * day;
        e.with("days", days)
    };
    store.audit(&[aged(500), aged(41), aged(39)]).unwrap();
    let server = beam_server::spawn(Config { audit_keep_days: 40, ..config() }, store.clone()).await.unwrap();
    let start = std::time::Instant::now();
    let left = || store.audit_log(&AuditFilter { events: vec![Event::SignOut], ..AuditFilter::default() }, 9).unwrap();
    while left().len() != 1 {
        assert!(start.elapsed().as_secs() < 5, "{:?}", left());
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(left()[0].entry.detail["days"], "39");
    server.stop().await;
}

/// The file store: a write that a crash cut off is no entry, and an entry whose change could not be stored
/// is taken back.
#[test]
fn the_audit_file_has_whole_entries_of_things_that_happened() {
    let dir = std::env::temp_dir().join(format!("beam-audit-{}", random_hex(4)));
    let store = FileStore::open(&dir).unwrap();
    let entry = |n: u32| AuditEntry::now(Event::RoleChanged, None).with("n", n);
    let seqs = |store: &FileStore| store.audit_log(&AuditFilter::default(), 9).unwrap().iter().map(|r| r.seq).collect::<Vec<_>>();
    store.set_grant("m-1", "u-1", None, &[entry(1)]).unwrap();
    // `store.json` cannot be written: its temporary file is a folder.
    std::fs::create_dir(dir.join("store.json.tmp")).unwrap();
    assert!(store.set_grant("m-1", "u-1", Some(archimate_core::sync::Role::Owner), &[entry(2)]).is_err());
    assert_eq!((seqs(&store), store.grants("m-1").unwrap().len()), (vec![1], 0));
    std::fs::remove_dir(dir.join("store.json.tmp")).unwrap();
    store.audit(&[entry(3), entry(4)]).unwrap();
    assert_eq!(seqs(&store), [3, 2, 1]);
    drop(store);
    let path = dir.join("audit.jsonl");
    let whole = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{whole}{{\"seq\":4,\"ti")).unwrap();
    let store = FileStore::open(&dir).unwrap();
    store.audit(&[entry(5)]).unwrap();
    assert_eq!(seqs(&store), [4, 3, 2, 1]);
    drop(store);
    std::fs::remove_dir_all(dir).ok();
}

/// What the audit log and the metrics cost. A measurement, not a test:
/// `cargo test --release -p beam-server --features sqlite --test audit -- --ignored --nocapture`
#[cfg(feature = "sqlite-system")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn measure_the_audit_log_and_the_metrics() {
    use archimate_core::edit::Command;
    use archimate_core::sync::{ClientMsg, Role, ServerMsg};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("beam-audit-{}", random_hex(4)));
    let c = Config {
        store: beam_server::StoreKind::Sqlite,
        data_dir: dir.clone(),
        metrics_listen: Some("127.0.0.1:0".into()),
        submits_per_second: 1_000_000,
        ..config()
    };
    let store = beam_server::open_store(&c).unwrap();
    let show = |what: &str, mut t: Vec<Duration>| {
        t.sort_unstable();
        println!("{what}: {} times, median {:.2?}, 95 % {:.2?}, longest {:.2?}", t.len(), t[t.len() / 2], t[t.len() * 95 / 100], t[t.len() - 1]);
    };
    let server = beam_server::spawn(c, store.clone()).await.unwrap();
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    user(addr, &admin, "anna").await;
    let anna = store.user_by_name("anna").unwrap().unwrap().id;
    let model = upload(addr, &admin, BASIC).await;

    for (what, entries) in [("a role change alone", 0), ("a role change with its entry", 1), ("a role change alone, again", 0)] {
        let mut times = Vec::new();
        for n in 0..500 {
            let role = [Role::Viewer, Role::Editor][n % 2];
            let audit = vec![AuditEntry::now(Event::RoleChanged, Some(&anna)).user(&anna).model(&model).with("role", "viewer").with("was", "editor"); entries];
            let start = Instant::now();
            store.set_grant(&model, &anna, Some(role), &audit).unwrap();
            times.push(start.elapsed());
        }
        show(what, times);
    }
    let start = Instant::now();
    let rows: Vec<AuditEntry> = (0..10_000).map(|_| AuditEntry::now(Event::SignIn, Some(&anna))).collect();
    for _ in 0..50 {
        store.audit(&rows).unwrap();
    }
    println!("(500,000 entries made in {:.1?}, the database has {} MB)", start.elapsed(), std::fs::metadata(dir.join("beam.db")).unwrap().len() >> 20);

    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    let mut n = 0;
    let (scraping, reading) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (scrapes, reads) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let metrics = server.metrics.unwrap();
    tokio::spawn({
        let (on, count) = (scraping.clone(), scrapes.clone());
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(10)).await;
                if on.load(Ordering::Relaxed) {
                    http(metrics, "GET", "/metrics", &[], "").await;
                    count.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    });
    tokio::spawn({
        let (on, count, admin) = (reading.clone(), reads.clone(), admin.clone());
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(10)).await;
                if on.load(Ordering::Relaxed) {
                    // Matches nothing: goes through the whole log.
                    http(addr, "GET", "/api/audit?user=u-nobody", &[("cookie", &admin)], "").await;
                    count.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    });
    for (what, scrape, read) in [
        ("a change, submit to ack", false, false),
        ("  with scrapes without a pause", true, false),
        ("  while somebody searches the audit log", false, true),
        ("a change, again", false, false),
    ] {
        scraping.store(scrape, Ordering::Relaxed);
        reading.store(read, Ordering::Relaxed);
        let mut times = Vec::new();
        for _ in 0..1000 {
            let command = Box::new(Command::Rename { id: customer.clone(), name: format!("v{n}") });
            let start = Instant::now();
            send(&mut ws, &ClientMsg::Submit { tx: format!("t{n}"), base: n, command, ids: None }).await;
            assert!(matches!(recv(&mut ws).await, ServerMsg::Ack { .. }));
            times.push(start.elapsed());
            n += 1;
        }
        show(what, times);
    }
    println!("({} scrapes, {} searches)", scrapes.load(Ordering::Relaxed), reads.load(Ordering::Relaxed));
    let start = Instant::now();
    http(addr, "GET", "/api/audit/export", &[("cookie", &admin)], "").await;
    println!("an export of 100,000 entries: {:.1?}", start.elapsed());
    server.stop().await;
    std::fs::remove_dir_all(dir).ok();
}
