//! Test helpers: a server on an ephemeral port, a small HTTP client and a WebSocket client that
//! speaks the sync protocol.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use archimate_core::sync::{Applied, ClientMsg, ServerMsg, PROTOCOL};
use beam_server::store::{MemoryStore, Store};
use beam_server::v1::CODES;
use beam_server::{Config, Running, StoreKind};
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{HeaderMap, Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

pub const BASIC: &str = include_str!("../../../../tests/fixtures/basic.archimate");
pub const ADMIN: (&str, &str) = ("admin", "admin-password");

pub fn config() -> Config {
    Config {
        listen: "127.0.0.1:0".into(),
        store: StoreKind::Memory,
        admin_user: Some(ADMIN.0.into()),
        admin_password: Some(ADMIN.1.into()),
        log: "warn".into(),
        ..Config::default()
    }
}

/// A server with a memory store (returned too, to look into it).
pub async fn start() -> (Running, Arc<MemoryStore>) {
    start_with(config()).await
}

pub async fn start_with(config: Config) -> (Running, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::new());
    let running = beam_server::spawn(config, store.clone() as Arc<dyn Store>).await.expect("server starts");
    (running, store)
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Resp {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&self.body)))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// One HTTP/1.1 request; `headers` may name `cookie` and `origin`.
pub async fn http(addr: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: impl Into<Bytes>) -> Resp {
    let stream = TcpStream::connect(addr).await.unwrap();
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
    tokio::spawn(conn);
    let mut req = Request::builder().method(method).uri(path).header("host", addr.to_string());
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = sender.send_request(req.body(Full::new(body.into())).unwrap()).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    Resp { status, headers, body }
}

/// `GET` an answer that does not end, until it has `end`: its content type and the text so far.
pub async fn stream_until(addr: SocketAddr, path: &str, headers: &[(&str, &str)], end: &str) -> (String, String) {
    let stream = TcpStream::connect(addr).await.unwrap();
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
    let conn = tokio::spawn(conn);
    let mut req = Request::get(path).header("host", addr.to_string());
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut res = sender.send_request(req.body(Full::new(Bytes::new())).unwrap()).await.unwrap();
    let mut text = Vec::new();
    while !String::from_utf8_lossy(&text).contains(end) {
        let frame = tokio::time::timeout(Duration::from_secs(10), res.frame()).await.expect("more in time").expect("more").unwrap();
        text.extend_from_slice(frame.data_ref().unwrap());
    }
    conn.abort();
    (res.headers()["content-type"].to_str().unwrap().to_string(), String::from_utf8(text).unwrap())
}

/// The origin a browser on the server's own page sends.
pub fn origin(addr: SocketAddr) -> String {
    format!("http://{addr}")
}

/// Sign in; returns the `Cookie` header value.
pub async fn login(addr: SocketAddr, user: &str, password: &str) -> String {
    let body = serde_json::json!({ "username": user, "password": password }).to_string();
    let r = http(addr, "POST", "/api/login", &[("content-type", "application/json"), ("origin", &origin(addr))], body).await;
    assert_eq!(r.status, StatusCode::OK, "login {user}: {}", r.text());
    let cookie = r.headers.get("set-cookie").unwrap().to_str().unwrap();
    cookie.split(';').next().unwrap().to_string()
}

/// Admin creates `user` (password `<user>-password`) and returns their cookie.
pub async fn user(addr: SocketAddr, admin: &str, name: &str) -> String {
    let body = serde_json::json!({ "username": name, "password": format!("{name}-password"), "name": name.to_uppercase() }).to_string();
    let r = http(addr, "POST", "/api/users", &[("cookie", admin), ("content-type", "application/json"), ("origin", &origin(addr))], body).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    login(addr, name, &format!("{name}-password")).await
}

/// Upload `file` as a new model; returns its id.
pub async fn upload(addr: SocketAddr, cookie: &str, file: &str) -> String {
    let r = http(addr, "POST", "/api/models?name=Shared", &[("cookie", cookie), ("origin", &origin(addr))], file.to_string()).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    r.json()["id"].as_str().unwrap().to_string()
}

/// Wait until the model's actor has finished what it was doing (a snapshot after an ack, say):
/// it handles one message at a time, so a download through it answers after that.
pub async fn settled(addr: SocketAddr, cookie: &str, model: &str) {
    let r = http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", cookie)], "").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
}

pub async fn grant(addr: SocketAddr, owner: &str, model: &str, username: &str, role: &str) {
    let body = serde_json::json!({ "role": role }).to_string();
    let r = http(
        addr,
        "PUT",
        &format!("/api/models/{model}/grants/{username}"),
        &[("cookie", owner), ("content-type", "application/json"), ("origin", &origin(addr))],
        body,
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text());
}

pub type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

/// Open the model's WebSocket with a cookie and an origin; `Err` holds the HTTP status of a refusal.
pub async fn connect(addr: SocketAddr, model: &str, cookie: Option<&str>, origin: Option<&str>) -> Result<Ws, StatusCode> {
    let mut req = format!("ws://{addr}/api/models/{model}/ws").into_client_request().unwrap();
    if let Some(c) = cookie {
        req.headers_mut().insert("cookie", c.parse().unwrap());
    }
    if let Some(o) = origin {
        req.headers_mut().insert("origin", o.parse().unwrap());
    }
    match tokio_tungstenite::connect_async(req).await {
        Ok((ws, _)) => Ok(ws),
        Err(tokio_tungstenite::tungstenite::Error::Http(res)) => Err(res.status()),
        Err(e) => panic!("connect: {e}"),
    }
}

pub async fn send(ws: &mut Ws, msg: &ClientMsg) {
    ws.send(Message::text(serde_json::to_string(msg).unwrap())).await.unwrap();
}

/// The next protocol message (pings skipped); panics after 5 s.
pub async fn recv(ws: &mut Ws) -> ServerMsg {
    try_recv(ws, Duration::from_secs(5)).await.expect("a message within 5 s")
}

/// The next protocol message within `wait`, if any (`None` also when the connection closed).
pub async fn try_recv(ws: &mut Ws, wait: Duration) -> Option<ServerMsg> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let next = tokio::time::timeout_at(deadline, ws.next()).await.ok()??;
        match next {
            Ok(Message::Text(t)) => return Some(serde_json::from_str(&t).unwrap_or_else(|e| panic!("{e}: {t}"))),
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
            Ok(_) | Err(_) => return None,
        }
    }
}

/// Does the server close the connection (within 5 s), after any messages?
pub async fn closed(ws: &mut Ws) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        match tokio::time::timeout_at(deadline, ws.next()).await {
            Err(_) => return false,
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => return true,
            Ok(Some(Ok(_))) => continue,
        }
    }
}

pub fn join(model: &str, version: Option<u64>) -> ClientMsg {
    ClientMsg::Join { model: model.into(), protocol: PROTOCOL, version, mark: None }
}

/// Connect, join and read `joined` plus the snapshot or catchup.
pub async fn joined(addr: SocketAddr, model: &str, cookie: &str, version: Option<u64>) -> (Ws, ServerMsg, ServerMsg) {
    joined_with(addr, cookie, join(model, version)).await
}

/// As [`joined`], for a client whose last transaction was `last`.
pub async fn joined_after(addr: SocketAddr, model: &str, cookie: &str, last: &Applied) -> (Ws, ServerMsg, ServerMsg) {
    joined_with(addr, cookie, ClientMsg::Join { model: model.into(), protocol: PROTOCOL, version: Some(last.version), mark: Some(last.mark()) }).await
}

async fn joined_with(addr: SocketAddr, cookie: &str, join: ClientMsg) -> (Ws, ServerMsg, ServerMsg) {
    let ClientMsg::Join { model, .. } = &join else { panic!("{join:?}") };
    let mut ws = connect(addr, model, Some(cookie), Some(&origin(addr))).await.expect("WebSocket opens");
    send(&mut ws, &join).await;
    let joined = recv(&mut ws).await;
    assert!(matches!(joined, ServerMsg::Joined { .. }), "{joined:?}");
    let state = recv(&mut ws).await;
    (ws, joined, state)
}

/// The model in a `snapshot` message.
pub fn snapshot_model(msg: &ServerMsg) -> (u64, archimate_core::Model) {
    use base64::Engine;
    match msg {
        ServerMsg::Snapshot { version, file, .. } => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(file).unwrap();
            (*version, archimate_core::archive::load(&bytes).unwrap())
        }
        other => panic!("expected a snapshot, got {other:?}"),
    }
}

/// The id of the element called `name`.
pub fn element(model: &archimate_core::Model, name: &str) -> String {
    model.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("no element {name}")).common.id.clone()
}

// ───────────────────────── /api/v1 ─────────────────────────

pub async fn call(addr: SocketAddr, cookie: &str, method: &str, path: &str, body: Value) -> Resp {
    http(addr, method, path, &[("cookie", cookie), ("content-type", "application/json"), ("origin", &origin(addr))], body.to_string()).await
}

/// Make a token in the session `cookie`, without a word about scopes; returns (id, token).
pub async fn make_token(addr: SocketAddr, cookie: &str) -> (String, String) {
    made(call(addr, cookie, "POST", "/api/me/tokens", json!({ "name": "test" })).await)
}

pub async fn make_token_for(addr: SocketAddr, cookie: &str, scopes: &[&str]) -> (String, String) {
    made(call(addr, cookie, "POST", "/api/me/tokens", json!({ "name": "test", "scopes": scopes })).await)
}

fn made(r: Resp) -> (String, String) {
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    (r.json()["id"].as_str().unwrap().into(), r.json()["token"].as_str().unwrap().into())
}

pub async fn api(addr: SocketAddr, token: &str, path: &str) -> Resp {
    http(addr, "GET", &format!("/api/v1{path}"), &[("authorization", &format!("Bearer {token}"))], "").await
}

/// Status and code of a problem, whose form is checked, too.
pub fn code(r: &Resp) -> (u16, String) {
    assert_eq!(r.headers["content-type"], "application/problem+json", "{}", r.text());
    let p = r.json();
    let code = p["code"].as_str().unwrap().to_string();
    let known = CODES.iter().find(|(c, ..)| *c == code).unwrap_or_else(|| panic!("{code} is not in CODES"));
    assert_eq!((p["status"].as_u64(), p["title"].as_str(), r.status.as_u16()), (Some(known.1.into()), Some(known.2), known.1));
    assert!(p["type"].as_str().unwrap().ends_with(&format!("docs/api.md#{code}")));
    assert!(!p["detail"].as_str().unwrap().is_empty());
    (known.1, code)
}

pub fn problem(status: u16, code: &str) -> (u16, String) {
    (status, code.into())
}
