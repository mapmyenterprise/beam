//! The event stream of `/api/v1` (story 65, step 3), against the real server.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use archimate_core::edit::Command;
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::auth::{new_access_token, random_hex, token_hash};
use beam_server::store::{AccessToken, MemoryStore, Scope, Store};
use beam_server::{Config, Running, StoreKind};
use common::*;
use http_body_util::{BodyExt, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::{HeaderMap, Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const SOON: Duration = Duration::from_secs(10);

/// An open stream. Dropping it closes the connection.
struct Events {
    status: StatusCode,
    headers: HeaderMap,
    body: Incoming,
    text: String,
    conn: tokio::task::JoinHandle<()>,
}

impl Drop for Events {
    fn drop(&mut self) {
        self.conn.abort();
    }
}

impl Events {
    /// The next block as it was sent; `None`: the stream has ended.
    async fn block(&mut self, wait: Duration) -> Option<String> {
        loop {
            if let Some((block, rest)) = self.text.split_once("\n\n") {
                let (block, rest) = (block.to_string(), rest.to_string());
                self.text = rest;
                return Some(block);
            }
            let frame = tokio::time::timeout(wait, self.body.frame()).await.expect("something arrives in time")?;
            let Ok(frame) = frame else { return None };
            self.text.push_str(std::str::from_utf8(frame.data_ref().unwrap()).unwrap());
        }
    }

    /// The next event: its id and its data, which is null for the id at the beginning.
    async fn next(&mut self) -> Option<(String, Value)> {
        let mut block = self.block(SOON).await?;
        while block == ":" {
            block = self.block(SOON).await?;
        }
        let field = |name: &str| block.lines().find_map(|l| l.strip_prefix(name)).map(str::to_string);
        let data = field("data: ").map_or(Value::Null, |d| serde_json::from_str(&d).unwrap());
        assert_eq!(field("event: ").as_deref(), data.is_object().then_some("transaction"), "{block}");
        Some((field("id: ").unwrap(), data))
    }

    async fn version(&mut self) -> Option<u64> {
        self.next().await.map(|(_, data)| data["version"].as_u64().unwrap())
    }

    async fn ended(&mut self) -> bool {
        self.next().await.is_none()
    }
}

/// `at` is `?since=…`, or a `Last-Event-ID`.
async fn listen(addr: SocketAddr, token: &str, model: &str, at: &str) -> Events {
    let stream = TcpStream::connect(addr).await.unwrap();
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
    let conn = tokio::spawn(async move { drop(conn.await) });
    let (query, last) = if at.starts_with('?') || at.is_empty() { (at, None) } else { ("", Some(at)) };
    let mut req =
        Request::get(format!("/api/v1/models/{model}/events{query}")).header("host", addr.to_string()).header("authorization", format!("Bearer {token}"));
    if let Some(last) = last {
        req = req.header("last-event-id", last);
    }
    let res = sender.send_request(req.body(Empty::<Bytes>::new()).unwrap()).await.unwrap();
    Events { status: res.status(), headers: res.headers().clone(), body: res.into_body(), text: String::new(), conn }
}

/// As [`listen`], and the id it begins with.
async fn listening(addr: SocketAddr, token: &str, model: &str, at: &str) -> (Events, String) {
    let mut events = listen(addr, token, model, at).await;
    assert_eq!(events.status, StatusCode::OK);
    let (id, data) = events.next().await.unwrap();
    assert!(data.is_null());
    (events, id)
}

/// Change the purpose of the model over the API; the version it has then.
async fn change(addr: SocketAddr, token: &str, model: &str, text: &str) -> u64 {
    let body = json!({ "tx": random_hex(8), "label": "Change", "commands": [{ "type": "setPurpose", "text": text }] }).to_string();
    let headers = [("authorization", &*format!("Bearer {token}")), ("content-type", "application/json")];
    let r = http(addr, "POST", &format!("/api/v1/models/{model}/transactions"), &headers, body).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    r.json()["version"].as_u64().unwrap()
}

struct Setup {
    server: Running,
    store: Arc<MemoryStore>,
    addr: SocketAddr,
    admin: String,
    model: String,
    /// Of the administrator, for changes.
    token: String,
}

async fn setup(config: Config) -> Setup {
    let (server, store) = start_with(Config { api_requests_per_minute: 100_000, submits_per_second: 10_000, ..config }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (_, token) = make_token_for(addr, &admin, &["model:read", "model:write"]).await;
    Setup { server, store, addr, admin, model, token }
}

#[tokio::test]
async fn a_stream_has_what_was_missed_and_what_happens() {
    let Setup { server, addr, admin, model, token, .. } = setup(config()).await;
    for i in 1..=2 {
        assert_eq!(change(addr, &token, &model, &format!("Two\nlines {i}")).await, i);
    }
    let (mut all, start) = listening(addr, &token, &model, "?since=0").await;
    assert_eq!(start, "0");
    assert_eq!((all.headers["content-type"].to_str().unwrap(), all.headers["cache-control"].to_str().unwrap()), ("text/event-stream", "no-store"));
    assert_eq!(all.headers["x-accel-buffering"], "no");
    let (mut from_now, now) = listening(addr, &token, &model, "").await;
    let page = api(addr, &token, &format!("/models/{model}/transactions?since=0")).await.json();
    assert_eq!(page["position"], json!(now));

    // What a person does in the browser arrives, in the form `/transactions` has.
    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let id = element(&snapshot_model(&state).1, "Customer");
    send(&mut ws, &ClientMsg::Submit { tx: "by\nhand".into(), base: 2, ids: None, command: Box::new(Command::Rename { id, name: "Client".into() }) }).await;
    assert!(matches!(recv(&mut ws).await, ServerMsg::Ack { .. }));
    let page = api(addr, &token, &format!("/models/{model}/transactions?since=0")).await.json();
    for entry in page["transactions"].as_array().unwrap() {
        assert_eq!(all.next().await.unwrap(), (entry["position"].as_str().unwrap().to_string(), entry.clone()));
    }
    let (last, data) = from_now.next().await.unwrap();
    assert_eq!((&data["version"], &data["id"], &data["author"]["name"]), (&json!(3), &json!("by\nhand"), &json!(ADMIN.0)));

    // Last-Event-ID counts more than the parameter an EventSource repeats, and a version is good, too.
    for at in [last.as_str(), "3"] {
        assert_eq!(listening(addr, &token, &model, at).await.1, last);
    }
    for (at, expected) in [
        ("?since=4", problem(409, "unknown-version")),
        ("4", problem(409, "unknown-version")),
        ("18446744073709551615", problem(409, "unknown-version")),
        ("3-0123456789abcdef", problem(409, "unknown-version")),
        ("0-0123456789abcdef", problem(409, "unknown-version")),
        ("3-", problem(400, "invalid-parameter")),
        ("3-0123456789ABCDEF", problem(400, "invalid-parameter")),
        ("x", problem(400, "invalid-parameter")),
        ("?since=-1", problem(400, "invalid-parameter")),
        ("?from=1", problem(400, "invalid-parameter")),
    ] {
        let mut events = listen(addr, &token, &model, at).await;
        let body = events.body.frame().await.unwrap().unwrap().into_data().unwrap();
        assert_eq!(code(&Resp { status: events.status, headers: events.headers.clone(), body }), expected, "{at}");
    }
    server.stop().await;
}

/// Connections break all the time while others write: every change comes once, in order.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_missing_and_nothing_comes_twice() {
    const CHANGES: u64 = 400;
    let Setup { server, addr, model, token, .. } = setup(config()).await;
    let writer = {
        let (model, token) = (model.clone(), token.clone());
        tokio::spawn(async move {
            for i in 0..CHANGES {
                change(addr, &token, &model, &i.to_string()).await;
            }
        })
    };
    let readers = (1..=4u64).map(|reader| {
        let (model, token) = (model.clone(), token.clone());
        tokio::spawn(async move {
            let (mut at, mut seen, mut connections) = ("0".to_string(), 0, 0);
            while seen < CHANGES {
                let (mut events, _) = listening(addr, &token, &model, &at).await;
                connections += 1;
                // One of them stays connected.
                for _ in 0..if reader == 1 { CHANGES } else { reader * 7 } {
                    if seen == CHANGES {
                        break;
                    }
                    let (id, data) = events.next().await.unwrap();
                    assert_eq!(data["version"], json!(seen + 1), "connection {connections}");
                    (at, seen) = (id, seen + 1);
                }
            }
            connections
        })
    });
    let mut connections = Vec::new();
    for reader in readers.collect::<Vec<_>>() {
        connections.push(reader.await.unwrap());
    }
    writer.await.unwrap();
    assert!(connections[0] == 1 && connections[1] > 20, "{connections:?}");
    server.stop().await;
}

#[tokio::test]
async fn a_stream_ends_when_its_token_its_account_or_its_role_does() {
    let Setup { server, store, addr, admin, model, token: writer } = setup(config()).await;
    let path = |id: &str| format!("/api/users/{id}");
    let mut others = listening(addr, &writer, &model, "").await.0;
    let mut n = 0;
    for how in ["revoked", "expired", "disabled", "deleted", "password", "reset", "role", "no administrator"] {
        let name = format!("u{}", how.len() * 100 + n as usize);
        let cookie = user(addr, &admin, &name).await;
        let id = store.user_by_name(&name).unwrap().unwrap().id;
        match how {
            "no administrator" => assert_eq!(call(addr, &admin, "PATCH", &path(&id), json!({ "admin": true })).await.status, StatusCode::OK),
            _ => grant(addr, &admin, &model, &name, "viewer").await,
        }
        let (token_id, mut token) = make_token(addr, &cookie).await;
        if how == "expired" {
            token = new_access_token();
            let expires = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 + 1500;
            let info = AccessToken {
                id: "t-short".into(),
                user: id.clone(),
                name: "x".into(),
                scopes: vec![Scope::Read],
                token_hash: token_hash(&token),
                created: 0,
                expires,
                last_used: None,
            };
            store.create_token(&info, &[]).unwrap();
        }
        let mut events = listening(addr, &token, &model, "").await.0;
        n = change(addr, &writer, &model, how).await;
        assert_eq!(events.version().await, Some(n), "{how}");
        let done = match how {
            "revoked" => call(addr, &cookie, "DELETE", &format!("/api/me/tokens/{token_id}"), json!(null)).await.status,
            "disabled" => call(addr, &admin, "PATCH", &path(&id), json!({ "disabled": true })).await.status,
            "deleted" => call(addr, &admin, "DELETE", &path(&id), json!(null)).await.status,
            "password" => {
                call(addr, &cookie, "POST", "/api/me/password", json!({ "current": format!("{name}-password"), "new": "second-password" })).await.status
            }
            "reset" => call(addr, &admin, "POST", &format!("{}/password", path(&id)), json!({ "password": "third-password" })).await.status,
            "role" => call(addr, &admin, "DELETE", &format!("/api/models/{model}/grants/{name}"), json!(null)).await.status,
            "no administrator" => call(addr, &admin, "PATCH", &path(&id), json!({ "admin": false })).await.status,
            _ => {
                tokio::time::sleep(Duration::from_millis(1600)).await;
                StatusCode::OK
            }
        };
        assert!(done.is_success(), "{how}: {done}");
        // What comes after it is not sent any more, and the end does not wait for a change.
        let start = Instant::now();
        assert!(events.ended().await, "{how}");
        assert!(start.elapsed() < Duration::from_secs(1), "{how}: {:?}", start.elapsed());
        n = change(addr, &writer, &model, "after it").await;
        let again = listen(addr, &token, &model, "").await.status;
        assert!(matches!(again, StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND), "{how}: {again}");
    }
    for i in 1..=n {
        assert_eq!(others.version().await, Some(i), "somebody else's stream goes on");
    }
    server.stop().await;
}

#[tokio::test]
async fn streams_count_as_connections_and_are_in_the_metrics() {
    let Setup { server, addr, admin, model, token, .. } =
        setup(Config { max_connections_per_user: 2, metrics_listen: Some("127.0.0.1:0".into()), ..config() }).await;
    let metrics = server.metrics.unwrap();
    let open = || async {
        let text = http(metrics, "GET", "/metrics", &[], "").await.text();
        text.lines().find_map(|l| l.strip_prefix("beam_event_streams ")).unwrap().parse::<u32>().unwrap()
    };
    let (_ws, ..) = joined(addr, &model, &admin, None).await;
    let first = listening(addr, &token, &model, "").await.0;
    assert_eq!(open().await, 1);
    let refused = listen(addr, &token, &model, "").await;
    assert_eq!((refused.status, refused.headers["retry-after"].to_str().unwrap()), (StatusCode::TOO_MANY_REQUESTS, "30"));
    // A client that is gone makes room.
    drop(first);
    let start = Instant::now();
    while open().await > 0 {
        assert!(start.elapsed() < SOON);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    listening(addr, &token, &model, "").await;
    server.stop().await;
}

/// A client that asks and then does not read.
async fn stuck(addr: SocketAddr, token: &str, model: &str) -> TcpStream {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(4096).unwrap();
    let mut stream = socket.connect(addr).await.unwrap();
    let request = format!("GET /api/v1/models/{model}/events?since=0 HTTP/1.1\r\nhost: {addr}\r\nauthorization: Bearer {token}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    stream
}

#[tokio::test(flavor = "multi_thread")]
async fn who_does_not_read_holds_up_nobody() {
    let Setup { server, addr, admin, model, token, .. } = setup(config()).await;
    let bob = user(addr, &admin, "bob").await;
    grant(addr, &admin, &model, "bob", "viewer").await;
    let (bobs, slow_token) = make_token(addr, &bob).await;
    let mut slow = stuck(addr, &slow_token, &model).await;
    let mut revoked = stuck(addr, &slow_token, &model).await;
    let mut quick = listening(addr, &token, &model, "").await.0;
    // Far more than the buffers in between take.
    let big = "x".repeat(1 << 20);
    for i in 1..=12 {
        change(addr, &token, &model, &format!("{i} {big}")).await;
        assert_eq!(quick.version().await, Some(i));
    }
    // The slow one gets all of it when it reads.
    let mut text = Vec::new();
    let mut part = vec![0; 1 << 20];
    let mut done = false;
    while !done {
        let n = tokio::time::timeout(SOON, slow.read(&mut part)).await.unwrap().unwrap();
        assert!(n > 0);
        text.extend_from_slice(&part[..n]);
        done = text[text.len().saturating_sub(n + 6)..].windows(6).any(|w| w == b"id: 12");
    }
    // One whose token is revoked meanwhile gets what was on its way, and then the end.
    assert_eq!(call(addr, &bob, "DELETE", &format!("/api/me/tokens/{bobs}"), json!(null)).await.status, StatusCode::NO_CONTENT);
    let mut rest = Vec::new();
    loop {
        let n = tokio::time::timeout(SOON, revoked.read(&mut part)).await.unwrap().unwrap();
        rest.extend_from_slice(&part[..n]);
        // The connection stays for the next request; the body has ended.
        if n == 0 || rest.ends_with(b"\r\n0\r\n\r\n") {
            break;
        }
    }
    assert!(rest.len() < 6 << 20, "{} bytes after the end of the token", rest.len());

    // A server that stops does not wait for it either.
    let _never_reads = stuck(addr, &token, &model).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let start = Instant::now();
    server.stop().await;
    assert!(quick.ended().await);
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
}

#[tokio::test]
async fn a_model_is_unloaded_while_a_program_listens() {
    let Setup { server, addr, model, token, .. } = setup(Config { idle_unload_seconds: 1, ..config() }).await;
    let mut events = listening(addr, &token, &model, "").await.0;
    for i in 1..=2 {
        let start = Instant::now();
        while server.app.hub.is_loaded(&model) {
            assert!(start.elapsed() < SOON);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        change(addr, &token, &model, &format!("{i}")).await;
        assert_eq!(events.version().await, Some(i));
    }
    // Stopping ends the stream at once.
    let start = Instant::now();
    server.stop().await;
    assert!(events.ended().await);
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
}

#[tokio::test]
async fn a_quiet_stream_shows_that_it_is_alive() {
    let Setup { server, addr, model, token, .. } = setup(config()).await;
    let mut events = listening(addr, &token, &model, "").await.0;
    assert_eq!(events.block(Duration::from_secs(25)).await.as_deref(), Some(":"));
    change(addr, &token, &model, "x").await;
    assert_eq!(events.version().await, Some(1));
    server.stop().await;
}

fn copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// A backup is restored, and others take the model past the version a program knows.
#[tokio::test]
async fn a_position_of_a_history_that_is_gone_is_noticed() {
    let dir = std::env::temp_dir().join(format!("beam-events-{}", random_hex(4)));
    let at = |name: &str| Config { store: StoreKind::File, data_dir: dir.join(name), ..config() };
    let run = |c: Config| async move { beam_server::spawn(c.clone(), beam_server::open_store(&c).unwrap()).await.unwrap() };
    let first = run(at("data")).await;
    let admin = login(first.addr, ADMIN.0, ADMIN.1).await;
    let model = upload(first.addr, &admin, BASIC).await;
    let (_, token) = make_token_for(first.addr, &admin, &["model:read", "model:write"]).await;
    let write = |addr, text: &'static str| {
        let (token, model) = (token.clone(), model.clone());
        async move { change(addr, &token, &model, text).await }
    };
    write(first.addr, "1").await;
    first.stop().await;
    copy(&dir.join("data"), &dir.join("backup"));

    let second = run(at("data")).await;
    write(second.addr, "2").await;
    let since = |addr, at: &str| {
        let path = format!("/models/{model}/transactions?since={at}");
        let token = token.clone();
        async move { api(addr, &token, &path).await }
    };
    let list = since(second.addr, "0").await.json();
    let positions: Vec<&str> = list["transactions"].as_array().unwrap().iter().map(|t| t["position"].as_str().unwrap()).collect();
    assert_eq!(list["position"], positions[1]);
    second.stop().await;

    let third = run(at("backup")).await;
    let addr = third.addr;
    assert_eq!(code(&since(addr, positions[1]).await), problem(409, "unknown-version"), "it is not there yet");
    write(addr, "another 2").await;
    write(addr, "another 3").await;
    // Both ways tell, and what is the same in both histories goes on.
    assert_eq!(code(&since(addr, positions[1]).await), problem(409, "unknown-version"));
    assert_eq!(listen(addr, &token, &model, positions[1]).await.status, StatusCode::CONFLICT);
    assert_eq!(since(addr, positions[0]).await.json()["transactions"][0]["version"], 2);
    assert_eq!(listening(addr, &token, &model, positions[0]).await.0.version().await, Some(2));
    // A version alone works as it did.
    let r = since(addr, "2").await.json();
    assert_eq!((&r["next"], &r["transactions"].as_array().unwrap().len()), (&json!(3), &1));
    third.stop().await;
    std::fs::remove_dir_all(dir).ok();
}
