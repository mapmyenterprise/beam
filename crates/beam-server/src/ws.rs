//! `GET /api/models/{id}/ws` (backlog 19.2; concept §3.2): the sync protocol of
//! `archimate_core::sync` as JSON text frames.
//!
//! Before the upgrade: a session (`401` without one) and an allowed `Origin` (`403`, cross-site
//! WebSocket hijacking). After it the client sends `join` within [`JOIN_TIMEOUT`]; a wrong protocol
//! version, an unknown model or no role is answered with `refused` and the connection closes.
//! Limits per connection: `max_message_bytes` per message (told in `joined`), `submits_per_second`
//! commands (more closes the connection with `refused: rate-limit`; a large one, an import, counts as
//! one per [`COMMAND_BYTES`]), `presence_per_second` presence updates (the
//! rest is merged into the next one). A user has at most `max_connections_per_user` of them, the event
//! streams of `/api/v1` included.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use archimate_core::sync::{ClientMsg, Presence, ServerMsg, PROTOCOL};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::auth::SessionWatch;
use crate::hub::{reason, At, HubError, Member};
use crate::store::User;
use crate::{api::ApiError, App};

/// Time for the first message (`join`).
pub const JOIN_TIMEOUT: Duration = Duration::from_secs(30);
/// The server pings this often; a client silent for [`SILENCE`] is disconnected.
const PING_EVERY: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(90);
/// A command message counts as one command per this many bytes, begun ones too.
pub(crate) const COMMAND_BYTES: usize = 1 << 20;

/// The open connections and event streams by user.
#[derive(Default)]
pub struct Connections(Mutex<HashMap<String, usize>>);

/// One of them, until it is dropped.
pub(crate) struct Open {
    app: App,
    user: String,
}

impl Connections {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Open {
    /// `None`: the user has as many as one may have.
    pub(crate) fn new(app: &App, user: &str) -> Option<Open> {
        let mut map = app.connections.map();
        let n = map.entry(user.to_string()).or_default();
        if *n >= app.config.max_connections_per_user {
            return None;
        }
        *n += 1;
        Some(Open { app: app.clone(), user: user.to_string() })
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut map = self.app.connections.map();
        if let Some(n) = map.get_mut(&self.user) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.user);
            }
        }
    }
}

pub async fn upgrade(State(app): State<App>, Path(model): Path<String>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let watch = app.sessions.watch(&headers);
    let Some(user) = app.user(&headers) else {
        return ApiError::new(StatusCode::UNAUTHORIZED, "unauthenticated", "Sign in first").into_response();
    };
    if crate::auth::origin_allowed(&headers, &app.config) != Some(true) {
        tracing::warn!(user = %user.id, origin = ?headers.get(axum::http::header::ORIGIN), "WebSocket from a foreign origin refused");
        return ApiError::new(StatusCode::FORBIDDEN, "origin", "This origin may not connect").into_response();
    }
    let limit = app.config.max_message_bytes;
    ws.max_message_size(limit).max_frame_size(limit).on_upgrade(move |mut socket| async move {
        let Some(_open) = Open::new(&app, &user.id) else {
            tracing::warn!(user = %user.id, "WebSocket refused: too many are open");
            return refuse(&mut socket, reason::TOO_MANY_CONNECTIONS).await;
        };
        connection(app, model, user, watch, socket).await;
    })
}

async fn send(socket: &mut WebSocket, msg: &ServerMsg) -> bool {
    let text = serde_json::to_string(msg).expect("server messages serialise");
    socket.send(Message::Text(text.into())).await.is_ok()
}

/// Send `refused` and close.
async fn refuse(socket: &mut WebSocket, why: &str) {
    let _ = send(socket, &ServerMsg::Refused { reason: why.into() }).await;
    let _ = socket.send(Message::Close(Some(CloseFrame { code: 1008, reason: why.into() }))).await;
}

/// The first message, if it is a `join`: model, protocol and where the client is.
async fn first_join(socket: &mut WebSocket) -> Result<(String, u32, Option<At>), &'static str> {
    let next = tokio::time::timeout(JOIN_TIMEOUT, async {
        loop {
            match socket.recv().await {
                Some(Ok(Message::Text(text))) => return Some(text),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return None,
            }
        }
    })
    .await;
    let text = match next {
        Err(_) => return Err(reason::TIMEOUT),
        Ok(None) => return Err(""),
        Ok(Some(t)) => t,
    };
    match serde_json::from_str::<ClientMsg>(&text) {
        Ok(ClientMsg::Join { model, protocol, version, mark }) => Ok((model, protocol, version.map(|v| (v, mark)))),
        _ => Err(reason::BAD_REQUEST),
    }
}

/// A token bucket: `rate` per second, bursts of up to `rate`.
pub(crate) struct Bucket {
    rate: f64,
    tokens: f64,
    last: Instant,
}

impl Bucket {
    pub(crate) fn new(rate: u32) -> Bucket {
        Bucket { rate: f64::from(rate), tokens: f64::from(rate), last: Instant::now() }
    }

    /// Take `n` tokens, at most a full bucket.
    pub(crate) fn take(&mut self, n: usize) -> bool {
        let n = (n as f64).min(self.rate);
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.last).as_secs_f64() * self.rate).min(self.rate);
        self.last = now;
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            false
        }
    }
}

async fn connection(app: App, path_model: String, user: User, mut watch: SessionWatch, mut socket: WebSocket) {
    let (model, protocol, at) = match first_join(&mut socket).await {
        Ok(join) => join,
        Err("") => return,
        Err(why) => return refuse(&mut socket, why).await,
    };
    if protocol != PROTOCOL {
        return refuse(&mut socket, reason::PROTOCOL).await;
    }
    if model != path_model {
        return refuse(&mut socket, reason::BAD_REQUEST).await;
    }
    // The join may come a while after the upgrade: the account as it is now.
    let user = match app.active_user(&user.id) {
        Ok(Some(user)) if !watch.has_ended(&user.id) => user,
        Ok(_) => return refuse(&mut socket, reason::SIGNED_OUT).await,
        Err(_) => return refuse(&mut socket, reason::UNAVAILABLE).await,
    };
    let role = match app.access(&user, &model) {
        Ok(Some(role)) => role,
        Ok(None) if app.model_exists(&model) => return refuse(&mut socket, reason::NO_ACCESS).await,
        Ok(None) => return refuse(&mut socket, reason::NOT_FOUND).await,
        Err(_) => return refuse(&mut socket, reason::UNAVAILABLE).await,
    };
    let (out_tx, mut out) = mpsc::channel(app.hub_outbound());
    let member = match app.hub.join(&model, user.clone(), role, at, out_tx).await {
        Ok(m) => m,
        Err(HubError::Closing) => return refuse(&mut socket, reason::SHUTDOWN).await,
        Err(e) => {
            tracing::warn!(model, error = %e, "join failed");
            return refuse(&mut socket, reason::UNAVAILABLE).await;
        }
    };
    let _connected = app.metrics.connected();
    // A role that changed while joining, before the model knew this connection.
    if !matches!(app.current_role(&user.id, &model), Ok(now) if now == Some(role)) {
        app.follow_role(&user.id, &model).await;
    }
    tokio::select! {
        _ = serve(&app, &member, &mut socket, &mut out) => {}
        _ = watch.ended(&user.id) => refuse(&mut socket, reason::SIGNED_OUT).await,
    }
    member.leave().await;
}

async fn serve(app: &App, member: &Member, socket: &mut WebSocket, out: &mut mpsc::Receiver<ServerMsg>) {
    let mut commands = Bucket::new(app.config.submits_per_second);
    let presence_gap = Duration::from_secs_f64(1.0 / f64::from(app.config.presence_per_second));
    let mut next_presence = Instant::now();
    let mut pending: Option<Presence> = None;
    let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
    let mut last_heard = Instant::now();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let text = match incoming {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {
                        last_heard = Instant::now();
                        continue;
                    }
                    Some(Ok(Message::Binary(_))) => return refuse(socket, reason::BAD_REQUEST).await,
                    // Closed, too large, or broken.
                    _ => return,
                };
                last_heard = Instant::now();
                let msg = serde_json::from_str::<ClientMsg>(&text);
                if matches!(msg, Ok(ClientMsg::Submit { .. } | ClientMsg::Undo { .. } | ClientMsg::Redo { .. })) && !commands.take(text.len().div_ceil(COMMAND_BYTES)) {
                    return refuse(socket, reason::RATE_LIMIT).await;
                }
                let alive = match msg {
                    Ok(ClientMsg::Submit { tx, command, ids, .. }) => member.submit(tx, command, ids).await,
                    Ok(ClientMsg::Undo { tx, of, .. }) => member.undo(tx, of, false).await,
                    Ok(ClientMsg::Redo { tx, of, .. }) => member.undo(tx, of, true).await,
                    Ok(ClientMsg::Presence { presence }) => {
                        if Instant::now() >= next_presence {
                            next_presence = Instant::now() + presence_gap;
                            member.presence(presence).await
                        } else {
                            pending = Some(presence);
                            true
                        }
                    }
                    Ok(ClientMsg::Join { .. }) | Err(_) => return refuse(socket, reason::BAD_REQUEST).await,
                };
                if !alive {
                    return refuse(socket, reason::UNAVAILABLE).await;
                }
            }
            msg = out.recv() => match msg {
                Some(msg) => {
                    let last = matches!(msg, ServerMsg::Refused { .. });
                    if !send(socket, &msg).await {
                        return;
                    }
                    if last {
                        let _ = socket.send(Message::Close(Some(CloseFrame { code: 1008, reason: "refused".into() }))).await;
                        return;
                    }
                }
                // The model dropped this connection (it fell too far behind).
                None => {
                    let _ = socket.send(Message::Close(Some(CloseFrame { code: 1011, reason: "dropped".into() }))).await;
                    return;
                }
            },
            _ = tokio::time::sleep_until(next_presence), if pending.is_some() => {
                next_presence = Instant::now() + presence_gap;
                if let Some(p) = pending.take() {
                    member.presence(p).await;
                }
            }
            _ = ping.tick() => {
                if last_heard.elapsed() > SILENCE {
                    return refuse(socket, reason::TIMEOUT).await;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A large message (an import) counts as several commands, so that the bytes per second stay as
    /// limited as with small messages only.
    #[test]
    fn large_messages_use_up_the_command_rate() {
        let mut commands = Bucket::new(10);
        assert!(commands.take((3 * COMMAND_BYTES).div_ceil(COMMAND_BYTES)));
        assert!(commands.take(100usize.div_ceil(COMMAND_BYTES) * 7), "seven are left");
        assert!(!commands.take(1));
        // One larger than the whole rate still gets through, alone.
        let mut commands = Bucket::new(2);
        assert!(commands.take(8));
        assert!(!commands.take(1));
    }
}
