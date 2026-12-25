//! The REST API under `/api` (backlog 69, 70, 71; `docs/operations/server.md` lists it).
//!
//! JSON in camelCase; errors are `{ "error": "<code>", "message": "…" }` with a fitting status.
//! Every request that changes something must come without an `Origin` (not a browser) or with an
//! allowed one (NFR SEC-6); the session cookie is `SameSite=Lax` besides. The session cookie is the only
//! way in: a personal access token (made here) works in `/api/v1` ([`crate::v1`]) and nowhere else.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

use archimate_core::archive;
use archimate_core::ids::RepairedId;
use archimate_core::sync::Role;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, MatchedPath, Path, Query, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, SET_COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::{new_access_token, random_hex, token_hash, Passwords};
use crate::hub::HubError;
use crate::metrics;
use crate::store::{role_name, AccessToken, AuditEntry, Event, Invite, ModelInfo, Scope, StoreError, User, UserChange};
use crate::{audit, privacy, status, ws, App};

// ───────────────────────── errors ─────────────────────────

#[derive(Debug)]
pub struct ApiError {
    pub(crate) status: StatusCode,
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError { status, code, message: message.into() }
    }

    fn unauthenticated() -> ApiError {
        ApiError::new(StatusCode::UNAUTHORIZED, "unauthenticated", "Sign in first")
    }

    pub(crate) fn forbidden(message: &str) -> ApiError {
        ApiError::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    pub(crate) fn not_found(what: &str) -> ApiError {
        ApiError::new(StatusCode::NOT_FOUND, "not-found", format!("No such {what}"))
    }

    pub(crate) fn bad_request(message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::BAD_REQUEST, "bad-request", message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Body<'a> {
            error: &'a str,
            message: &'a str,
        }
        (self.status, [(CACHE_CONTROL, HeaderValue::from_static("no-store"))], Json(Body { error: self.code, message: &self.message })).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> ApiError {
        match e {
            StoreError::Exists(what) => ApiError::new(StatusCode::CONFLICT, "exists", format!("{what} exists already")),
            StoreError::NotFound(what) => ApiError::new(StatusCode::NOT_FOUND, "not-found", format!("{what} not found")),
            StoreError::Backend(e) => {
                tracing::error!(error = %e, "storage error");
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "storage", "The server could not read or write its storage")
            }
        }
    }
}

impl From<HubError> for ApiError {
    fn from(e: HubError) -> ApiError {
        tracing::warn!(error = %e, "model unavailable");
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "The model is not available right now")
    }
}

pub(crate) type ApiResult<T> = Result<T, ApiError>;

// ───────────────────────── extractors ─────────────────────────

/// The signed-in user (`401` without a session).
pub struct Caller(pub User);

impl FromRequestParts<App> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Self::Rejection> {
        app.user(&parts.headers).map(Caller).ok_or_else(ApiError::unauthenticated)
    }
}

/// The client's address: the socket's peer, or behind the proxy the last `X-Forwarded-For`
/// entry (the one the proxy added).
pub struct ClientIp(pub Option<IpAddr>);

impl FromRequestParts<App> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
        let forwarded = app
            .config
            .behind_proxy
            .then(|| {
                parts.headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit(',').next()).and_then(|ip| ip.trim().parse().ok())
            })
            .flatten();
        Ok(ClientIp(forwarded.or(peer)))
    }
}

/// Changing requests from a browser must come from an allowed origin.
async fn origin_guard(State(app): State<App>, request: Request, next: Next) -> Response {
    let changing = !matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if changing && crate::auth::origin_allowed(request.headers(), &app.config) == Some(false) {
        // The route, not the address: a token could be in that.
        let route = request.extensions().get::<MatchedPath>().map(MatchedPath::as_str);
        tracing::warn!(route, origin = ?request.headers().get(axum::http::header::ORIGIN), "request from a foreign origin refused");
        return ApiError::new(StatusCode::FORBIDDEN, "origin", "This origin may not change anything").into_response();
    }
    let mut response = next.run(request).await;
    response.headers_mut().entry(CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

/// The largest JSON body; a model file has its own limit.
const MAX_JSON: usize = 64 << 10;

pub fn routes(app: &App) -> Router<App> {
    Router::new()
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/me/password", post(change_password))
        .route("/me/export", get(privacy::export_own))
        .route("/me/tokens", get(list_tokens).post(create_token))
        .route("/me/tokens/{id}", delete(revoke_token))
        .route("/users", get(list_users).post(create_user))
        .route("/users/{id}", patch(change_user).delete(delete_user))
        .route("/users/{id}/password", post(reset_password))
        .route("/users/{id}/export", get(privacy::export_user))
        .route("/models", get(list_models).post(upload_model).layer(DefaultBodyLimit::max(app.config.max_upload_bytes)))
        .route("/models/{id}", get(model_info))
        .route("/models/{id}/file", get(download))
        .route("/models/{id}/grants", get(list_grants))
        .route("/models/{id}/grants/{username}", put(set_grant).delete(remove_grant))
        .route("/models/{id}/authors", get(list_authors))
        .route("/models/{id}/invites", get(list_invites).post(create_invite))
        .route("/models/{id}/invites/accept", post(accept_invite))
        .route("/models/{id}/invites/{invite}", delete(revoke_invite))
        .route("/models/{id}/ws", get(ws::upgrade))
        .route("/status", get(status::status))
        .route("/audit", get(audit::list))
        .route("/audit/export", get(audit::export))
        .fallback(|| async { ApiError::not_found("endpoint") })
        .layer(DefaultBodyLimit::max(MAX_JSON))
        .layer(middleware::from_fn_with_state(app.clone(), origin_guard))
}

// ───────────────────────── accounts ─────────────────────────

/// A user as the API shows them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserView {
    id: String,
    username: String,
    name: String,
    admin: bool,
}

impl From<&User> for UserView {
    fn from(u: &User) -> Self {
        UserView { id: u.id.clone(), username: u.username.clone(), name: u.name.clone(), admin: u.admin }
    }
}

/// An account as administrators see it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountView {
    #[serde(flatten)]
    user: UserView,
    disabled: bool,
    created: i64,
    last_sign_in: Option<i64>,
}

impl From<&User> for AccountView {
    fn from(u: &User) -> Self {
        AccountView { user: UserView::from(u), disabled: u.disabled, created: u.created, last_sign_in: u.last_sign_in }
    }
}

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
}

fn invalid_credentials() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "invalid-credentials", "Wrong user name or password")
}

/// `429` after too many wrong passwords for `username` or from `ip`. The try counts as a wrong one until
/// the limiter hears that it passed.
fn check_limit(app: &App, username: &str, ip: Option<IpAddr>) -> ApiResult<()> {
    if app.limiter.attempt(username, ip) {
        return Ok(());
    }
    app.metrics.count(metrics::SIGN_INS, &[("result", "limited")]);
    // Never what was typed as the name: sometimes it is the password.
    tracing::warn!(?ip, "password check refused: too many failures");
    Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too-many-attempts", "Too many wrong passwords; try again in a minute"))
}

async fn verify_password(app: &App, password: String, hash: Option<String>) -> bool {
    let checker = app.clone();
    if password.len() > crate::auth::MAX_PASSWORD {
        return false;
    }
    let turn = app.passwords.turn().await;
    tokio::task::spawn_blocking(move || {
        let _turn = turn;
        checker.passwords.verify(&password, hash.as_deref())
    })
    .await
    .unwrap_or(false)
}

/// The hash of a new password, if it follows the rules.
pub(crate) async fn hash_password(app: &App, password: String) -> ApiResult<String> {
    Passwords::check_new(&password).map_err(ApiError::bad_request)?;
    let hasher = app.clone();
    let turn = app.passwords.turn().await;
    let hash = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        hasher.passwords.hash(&password)
    });
    hash.await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()))?
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e))
}

/// `POST /api/login {username, password}` → the user and a new session cookie. Unknown name and
/// wrong password give the same answer in the same time; too many failures give `429`.
async fn login(State(app): State<App>, ClientIp(ip): ClientIp, headers: HeaderMap, Json(body): Json<LoginBody>) -> ApiResult<Response> {
    let username = body.username.trim().to_lowercase();
    check_limit(&app, &username, ip)?;
    let user = app.store.user_by_name(&username)?;
    let hash = user.as_ref().and_then(|u| u.password_hash.clone());
    let ok = verify_password(&app, body.password, hash).await;
    // A disabled account gets the answer of a wrong password.
    let known = user.as_ref().map(|u| u.id.clone());
    let Some(user) = user.filter(|u| ok && !u.disabled) else {
        app.metrics.count(metrics::SIGN_INS, &[("result", "failed")]);
        tracing::info!(user = known.as_deref(), ?ip, "sign-in failed");
        app.note_failed_sign_in(known.as_deref()).await;
        return Err(invalid_credentials());
    };
    app.limiter.passed(&username, ip);
    // A new session for every sign-in; the one the browser had ends.
    if let Some(old) = app.sessions.token(&headers) {
        app.sessions.remove(&old);
    }
    let token = app.sessions.create(&user.id);
    // The account may have changed while the password was checked; a change after this line ends
    // the new session itself.
    if !app.active_user(&user.id)?.is_some_and(|now| now.password_hash == user.password_hash) {
        app.sessions.remove(&token);
        return Err(invalid_credentials());
    }
    let entry = AuditEntry::now(Event::SignIn, Some(&user.id));
    let change = UserChange { last_sign_in: Some(entry.time), ..UserChange::default() };
    match app.store.update_user(&user.id, &change, std::slice::from_ref(&entry)) {
        Err(e @ StoreError::Backend(_)) => app.not_noted(&entry, &e),
        done => drop(done?),
    }
    app.metrics.count(metrics::SIGN_INS, &[("result", "ok")]);
    tracing::info!(user = %user.id, ?ip, "signed in");
    Ok(([(SET_COOKIE, app.sessions.set_cookie(&token))], Json(UserView::from(&user))).into_response())
}

/// `POST /api/logout`: the session ends on the server and the cookie is removed.
async fn logout(State(app): State<App>, headers: HeaderMap) -> Response {
    if let Some(token) = app.sessions.token(&headers) {
        let user = app.sessions.lookup(&token);
        app.sessions.remove(&token);
        if let Some(id) = user {
            app.note(AuditEntry::now(Event::SignOut, Some(&id))).await;
        }
    }
    (StatusCode::NO_CONTENT, [(SET_COOKIE, app.sessions.clear_cookie())]).into_response()
}

/// `GET /api/me`: who is signed in.
async fn me(Caller(user): Caller) -> Json<UserView> {
    Json(UserView::from(&user))
}

#[derive(Deserialize)]
struct ChangePassword {
    current: String,
    new: String,
}

/// `POST /api/me/password {current, new}` → `204`; every other session of the user ends, and so do
/// their access tokens: whoever could sign in may have made one. A wrong
/// current password is `403 wrong-password` and counts like a failed sign-in.
async fn change_password(
    State(app): State<App>,
    Caller(user): Caller,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(body): Json<ChangePassword>,
) -> ApiResult<StatusCode> {
    let _accounts = app.accounts.lock().await;
    // Again, now that nothing changes the account: a reset may have come first.
    let user = app.user(&headers).filter(|now| now.id == user.id).ok_or_else(ApiError::unauthenticated)?;
    check_limit(&app, &user.username, ip)?;
    let same = body.current == body.new;
    if !verify_password(&app, body.current, user.password_hash.clone()).await {
        app.metrics.count(metrics::SIGN_INS, &[("result", "failed")]);
        tracing::info!(user = %user.id, ?ip, "password change refused: wrong current password");
        app.note_failed_sign_in(Some(&user.id)).await;
        return Err(ApiError::new(StatusCode::FORBIDDEN, "wrong-password", "The current password is wrong"));
    }
    app.limiter.passed(&user.username, ip);
    if same {
        return Err(ApiError::bad_request("the new password must differ from the current one"));
    }
    let hash = hash_password(&app, body.new).await?;
    app.store.delete_tokens(&user.id)?;
    let entry = AuditEntry::now(Event::PasswordChanged, Some(&user.id));
    app.store.update_user(&user.id, &UserChange { password_hash: Some(hash), ..UserChange::default() }, &[entry])?;
    app.sessions.remove_user(&user.id, app.sessions.token(&headers).as_deref());
    app.rights_changed();
    tracing::info!(user = %user.id, "password changed; the user's other sessions and access tokens ended");
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────── personal access tokens (story 65) ─────────────────────────

/// How long an access token is valid unless its user says otherwise.
pub const TOKEN_DAYS: u32 = 90;
/// The longest an access token may be valid.
pub const MAX_TOKEN_DAYS: u32 = 365;
/// Access tokens one user may have, expired ones included.
pub const MAX_TOKENS: usize = 50;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenView {
    id: String,
    name: String,
    scopes: Vec<Scope>,
    created: i64,
    expires: i64,
    last_used: Option<i64>,
}

impl From<AccessToken> for TokenView {
    fn from(t: AccessToken) -> Self {
        TokenView { id: t.id, name: t.name, scopes: t.scopes, created: t.created, expires: t.expires, last_used: t.last_used }
    }
}

/// `GET /api/me/tokens`: the caller's access tokens, without the tokens themselves.
async fn list_tokens(State(app): State<App>, Caller(user): Caller) -> ApiResult<Json<Vec<TokenView>>> {
    Ok(Json(app.store.tokens(&user.id)?.into_iter().map(TokenView::from).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewToken {
    name: String,
    days: Option<u32>,
    scopes: Option<Vec<Scope>>,
}

/// An access token just made: only this answer has it.
#[derive(Debug, Serialize)]
struct NewTokenView {
    #[serde(flatten)]
    info: TokenView,
    token: String,
}

/// `POST /api/me/tokens {name, days?, scopes?}` → `201`, the access token with its secret.
async fn create_token(State(app): State<App>, Caller(user): Caller, headers: HeaderMap, Json(body): Json<NewToken>) -> ApiResult<Response> {
    let name = body.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::bad_request("a token needs a name of 1 to 100 characters"));
    }
    let days = body.days.unwrap_or(TOKEN_DAYS);
    if !(1..=MAX_TOKEN_DAYS).contains(&days) {
        return Err(ApiError::bad_request(format!("a token is valid for 1 to {MAX_TOKEN_DAYS} days")));
    }
    let asked = body.scopes.unwrap_or_else(|| vec![Scope::Read]);
    if !asked.contains(&Scope::Read) {
        return Err(ApiError::bad_request("a token needs the scope model:read, also one that writes"));
    }
    let scopes: Vec<Scope> = [Scope::Read, Scope::Write].into_iter().filter(|s| asked.contains(s)).collect();
    // A password change ends the tokens: none may slip in while one happens, from a session it ends.
    let _accounts = app.accounts.lock().await;
    let user = app.user(&headers).filter(|now| now.id == user.id).ok_or_else(ApiError::unauthenticated)?;
    if app.store.tokens(&user.id)?.len() >= MAX_TOKENS {
        return Err(ApiError::new(StatusCode::CONFLICT, "too-many-tokens", format!("At most {MAX_TOKENS} tokens; revoke one first")));
    }
    let token = new_access_token();
    let created = now_ms();
    let info = AccessToken {
        id: format!("t-{}", random_hex(16)),
        user: user.id,
        name,
        scopes,
        token_hash: token_hash(&token),
        created,
        expires: created + i64::from(days) * DAY_MS,
        last_used: None,
    };
    let writes = info.scopes.contains(&Scope::Write);
    let entry = AuditEntry::now(Event::TokenCreated, Some(&info.user)).with("token", &info.id).with("days", days).with("writes", writes);
    app.store.create_token(&info, &[entry])?;
    tracing::info!(user = %info.user, token = %info.id, days, writes, "access token created");
    Ok((StatusCode::CREATED, Json(NewTokenView { info: info.into(), token })).into_response())
}

/// `DELETE /api/me/tokens/{id}` → `204`: the token stops working.
async fn revoke_token(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let entry = AuditEntry::now(Event::TokenRevoked, Some(&user.id)).with("token", &id);
    app.store.delete_token(&user.id, &id, &[entry]).map_err(|e| match e {
        // Without the id: someone may have put the token there.
        StoreError::NotFound(_) => ApiError::not_found("token"),
        e => e.into(),
    })?;
    app.rights_changed();
    tracing::info!(user = %user.id, token = %id, "access token revoked");
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/users` (admin).
async fn list_users(State(app): State<App>, Caller(user): Caller) -> ApiResult<Json<Vec<AccountView>>> {
    if !user.admin {
        return Err(ApiError::forbidden("Only an administrator can list users"));
    }
    Ok(Json(app.store.users()?.iter().map(AccountView::from).collect()))
}

#[derive(Deserialize)]
struct NewUser {
    username: String,
    password: String,
    name: Option<String>,
    #[serde(default)]
    admin: bool,
}

/// A valid login name: 1–64 of `a–z 0–9 . _ - @`, lower case.
pub fn check_username(name: &str) -> Result<(), String> {
    let ok = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-_@".contains(c));
    ok.then_some(()).ok_or_else(|| "a user name has 1 to 64 of a–z, 0–9, '.', '-', '_' and '@'".to_string())
}

/// Create an account (with its password hashed); `by`: the administrator who does, none for the configuration.
pub async fn new_user(app: &App, username: &str, password: String, name: Option<String>, admin: bool, by: Option<&str>) -> ApiResult<User> {
    let username = username.trim().to_lowercase();
    check_username(&username).map_err(ApiError::bad_request)?;
    let hash = hash_password(app, password).await?;
    let user = User {
        id: format!("u-{}", random_hex(16)),
        name: name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| username.clone()),
        username,
        admin,
        created: now_ms(),
        password_hash: Some(hash),
        disabled: false,
        last_sign_in: None,
    };
    let entry = AuditEntry::now(Event::UserCreated, by).user(&user.id).with("admin", admin);
    app.store.create_user(&user, &[entry])?;
    Ok(user)
}

/// `POST /api/users {username, password, name?, admin?}` (admin) → `201` and the user.
async fn create_user(State(app): State<App>, Caller(caller): Caller, Json(body): Json<NewUser>) -> ApiResult<Response> {
    if !caller.admin {
        return Err(ApiError::forbidden("Only an administrator can create users"));
    }
    let user = new_user(&app, &body.username, body.password, body.name, body.admin, Some(&caller.id)).await?;
    // No names in this log: it can outlive the account.
    tracing::info!(admin = %caller.id, user = %user.id, "user created");
    Ok((StatusCode::CREATED, Json(AccountView::from(&user))).into_response())
}

/// Hold the accounts still for a change by an administrator, who must still be one.
async fn admin_change<'a>(app: &'a App, caller: &User) -> ApiResult<tokio::sync::MutexGuard<'a, ()>> {
    let guard = app.accounts.lock().await;
    match app.active_user(&caller.id)? {
        Some(now) if now.admin => Ok(guard),
        _ => Err(ApiError::forbidden("Only an administrator can change users")),
    }
}

/// Refused with `409 last-admin` when `user` is the only administrator who can sign in.
fn keep_an_admin(app: &App, user: &User) -> ApiResult<()> {
    if app.store.users()?.iter().any(|u| u.admin && !u.disabled && u.id != user.id) {
        return Ok(());
    }
    Err(ApiError::new(StatusCode::CONFLICT, "last-admin", "The server keeps at least one administrator"))
}

pub(crate) fn account(app: &App, id: &str) -> ApiResult<User> {
    app.store.user_by_id(id)?.ok_or_else(|| ApiError::not_found("user"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UserPatch {
    name: Option<String>,
    admin: Option<bool>,
    disabled: Option<bool>,
}

/// `PATCH /api/users/{id} {name?, admin?, disabled?}` (admin) → `200` and the account. Disabling
/// ends the user's sessions and connections; administrator rights follow on open connections.
async fn change_user(State(app): State<App>, Caller(caller): Caller, Path(id): Path<String>, Json(body): Json<UserPatch>) -> ApiResult<Json<AccountView>> {
    let _accounts = admin_change(&app, &caller).await?;
    let user = account(&app, &id)?;
    if user.admin && !user.disabled && (body.admin == Some(false) || body.disabled == Some(true)) {
        keep_an_admin(&app, &user)?;
    }
    let name = body.name.map(|n| n.trim().to_string());
    if name.as_ref().is_some_and(String::is_empty) {
        return Err(ApiError::bad_request("the name is empty"));
    }
    let entries: Vec<AuditEntry> = [
        name.as_ref().filter(|n| **n != user.name).map(|_| Event::UserRenamed),
        body.admin.filter(|a| *a != user.admin).map(|a| if a { Event::AdminGranted } else { Event::AdminRevoked }),
        body.disabled.filter(|d| *d != user.disabled).map(|d| if d { Event::UserDisabled } else { Event::UserEnabled }),
    ]
    .into_iter()
    .flatten()
    .map(|event| AuditEntry::now(event, Some(&caller.id)).user(&id))
    .collect();
    let changed = app.store.update_user(&id, &UserChange { name, admin: body.admin, disabled: body.disabled, ..UserChange::default() }, &entries)?;
    if changed.disabled && !user.disabled {
        app.sessions.remove_user(&id, None);
        app.rights_changed();
    }
    if changed.admin != user.admin {
        app.follow_roles(&id).await;
    }
    tracing::info!(admin = %caller.id, user = %id, is_admin = changed.admin, disabled = changed.disabled, "user changed");
    Ok(Json(AccountView::from(&changed)))
}

#[derive(Deserialize)]
struct ResetPassword {
    password: String,
}

/// `POST /api/users/{id}/password {password}` (admin) → `204`: a new initial password; the user's
/// sessions and access tokens end. Administrators change their own with `/api/me/password`.
async fn reset_password(State(app): State<App>, Caller(caller): Caller, Path(id): Path<String>, Json(body): Json<ResetPassword>) -> ApiResult<StatusCode> {
    let _accounts = admin_change(&app, &caller).await?;
    let user = account(&app, &id)?;
    if user.id == caller.id {
        return Err(ApiError::bad_request("change your own password with the current one"));
    }
    let hash = hash_password(&app, body.password).await?;
    app.store.delete_tokens(&id)?;
    let entry = AuditEntry::now(Event::PasswordReset, Some(&caller.id)).user(&id);
    app.store.update_user(&id, &UserChange { password_hash: Some(hash), ..UserChange::default() }, &[entry])?;
    app.sessions.remove_user(&id, None);
    app.rights_changed();
    tracing::info!(admin = %caller.id, user = %id, "password reset; the user's sessions and access tokens ended");
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/users/{id}` (admin) → `204`: name, password and roles are gone; the history keeps
/// the pseudonymous id, shown as "Former user #n".
async fn delete_user(State(app): State<App>, Caller(caller): Caller, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let _accounts = admin_change(&app, &caller).await?;
    let user = account(&app, &id)?;
    if user.admin && !user.disabled {
        keep_an_admin(&app, &user)?;
    }
    let number = app.store.delete_user(&id, &[AuditEntry::now(Event::UserDeleted, Some(&caller.id)).user(&id)])?;
    app.sessions.remove_user(&id, None);
    app.rights_changed();
    tracing::info!(admin = %caller.id, user = %id, number, "user deleted");
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────── models ─────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelView {
    id: String,
    name: String,
    created: i64,
    role: Role,
    /// After an upload: the objects of the file that got a new id (story 159).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    repaired: Vec<RepairedId>,
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The models `user` can open (an administrator: all), with their role.
pub(crate) fn models_of(app: &App, user: &User) -> ApiResult<Vec<(ModelInfo, Role)>> {
    let models = app.store.models()?;
    if user.admin {
        return Ok(models.into_iter().map(|m| (m, Role::Owner)).collect());
    }
    let grants = app.store.grants_of(&user.id)?;
    Ok(models.into_iter().filter_map(|m| Some((grants.iter().find(|(id, _)| *id == m.id)?.1, m))).map(|(role, m)| (m, role)).collect())
}

/// The caller's role on `id`; `404` if the model is unknown or they have none.
pub(crate) fn role_on(app: &App, user: &User, id: &str) -> ApiResult<(ModelInfo, Role)> {
    let model = app.store.model(id)?.ok_or_else(|| ApiError::not_found("model"))?;
    let role = app.access(user, id)?.ok_or_else(|| ApiError::not_found("model"))?;
    Ok((model, role))
}

/// `GET /api/models`: the models the caller can open (an administrator: all).
async fn list_models(State(app): State<App>, Caller(user): Caller) -> ApiResult<Json<Vec<ModelView>>> {
    let view = |(m, role): (ModelInfo, Role)| ModelView { id: m.id, name: m.name, created: m.created, role, repaired: vec![] };
    Ok(Json(models_of(&app, &user)?.into_iter().map(view).collect()))
}

#[derive(Deserialize)]
struct UploadQuery {
    name: Option<String>,
}

/// `POST /api/models?name=…` with an `.archimate` file (plain XML or Archi's ZIP) as the body:
/// a new shared model at version 0, the caller its owner → `201` and the model, with `repaired` if
/// objects of the file got new ids. `413 too-large` says which limit was hit: the file's or the model's.
async fn upload_model(State(app): State<App>, Caller(user): Caller, Query(q): Query<UploadQuery>, body: Result<Bytes, BytesRejection>) -> ApiResult<Response> {
    let too_large = |what: String| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too-large", what);
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => too_large(format!("The file is too large: at most {} bytes", app.config.max_upload_bytes)),
        _ => ApiError::bad_request("The body could not be read"),
    })?;
    if body.is_empty() {
        return Err(ApiError::bad_request("The body must be an .archimate file"));
    }
    // Reading a file takes a multiple of its size in memory: only a few at once.
    let turn = app.api.work.clone().acquire_owned().await.expect("never closed");
    let max = app.config.max_model_bytes;
    let parsed = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        archive::load_at_most(&body, max as u64).map(|m| (m.common.name.clone(), archive::save_with_all_images(&m), m.repaired.0))
    })
    .await
    .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()))?;
    let (model_name, file, repaired) = parsed.map_err(|e| match e {
        archimate_core::Error::TooLarge => too_large(format!("The model is too large: at most {max} bytes unpacked")),
        e => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid-model", format!("Not an Archi model: {e}")),
    })?;
    let name =
        q.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).or(model_name.filter(|n| !n.is_empty())).unwrap_or_else(|| "Untitled model".into());
    let info = ModelInfo { id: format!("m-{}", random_hex(16)), name, created: now_ms(), created_by: user.id.clone() };
    app.store.create_model(&info, &user.id, &file, &[AuditEntry::now(Event::ModelCreated, Some(&user.id)).model(&info.id)])?;
    tracing::info!(user = %user.id, model = %info.id, bytes = file.len(), repaired = repaired.len(), "model uploaded");
    Ok((StatusCode::CREATED, Json(ModelView { id: info.id, name: info.name, created: info.created, role: Role::Owner, repaired })).into_response())
}

/// `GET /api/models/{id}`.
async fn model_info(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Json<ModelView>> {
    let (m, role) = role_on(&app, &user, &id)?;
    Ok(Json(ModelView { id: m.id, name: m.name, created: m.created, role, repaired: vec![] }))
}

/// `Content-Disposition` for a download called after the model.
pub(crate) fn attachment(name: &str, extension: &str) -> HeaderValue {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || " .-_()".contains(c) { c } else { '_' }).collect();
    HeaderValue::from_str(&format!("attachment; filename=\"{}.{extension}\"", safe.trim())).unwrap_or(HeaderValue::from_static("attachment"))
}

/// `GET /api/models/{id}/file`: the current model as Archi saves it (`X-Beam-Version` names
/// its version).
async fn download(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Response> {
    let (m, _) = role_on(&app, &user, &id)?;
    let (version, file) = app.hub.file(&id).await?;
    tracing::info!(user = %user.id, model = %id, version, "model downloaded");
    app.note(AuditEntry::now(Event::ModelDownloaded, Some(&user.id)).model(&id).with("version", version)).await;
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
            (CONTENT_DISPOSITION, attachment(&m.name, "archimate")),
            (axum::http::HeaderName::from_static("x-beam-version"), HeaderValue::from(version)),
        ],
        file,
    )
        .into_response())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GrantView {
    user: UserView,
    role: Role,
}

fn owner_of(app: &App, user: &User, id: &str) -> ApiResult<()> {
    match role_on(app, user, id)?.1 {
        Role::Owner => Ok(()),
        _ => Err(ApiError::forbidden("Only an owner can share the model")),
    }
}

/// `GET /api/models/{id}/grants` (owner): who has which role.
async fn list_grants(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Json<Vec<GrantView>>> {
    owner_of(&app, &user, &id)?;
    let mut out = Vec::new();
    for (uid, role) in app.store.grants(&id)? {
        if let Some(u) = app.store.user_by_id(&uid)? {
            out.push(GrantView { user: UserView::from(&u), role });
        }
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
struct GrantBody {
    role: Role,
}

/// Would this change leave the model without an owner?
fn last_owner(app: &App, model: &str, user: &str, next: Option<Role>) -> ApiResult<bool> {
    let grants = app.store.grants(model)?;
    let owners = grants.iter().filter(|(_, r)| *r == Role::Owner).count();
    let is_owner = grants.iter().any(|(u, r)| u == user && *r == Role::Owner);
    Ok(is_owner && owners == 1 && next != Some(Role::Owner))
}

async fn change_grant(app: &App, caller: &User, id: &str, username: &str, role: Option<Role>) -> ApiResult<StatusCode> {
    owner_of(app, caller, id)?;
    let target = app.store.user_by_name(&username.to_lowercase())?.ok_or_else(|| ApiError::not_found("user"))?;
    if last_owner(app, id, &target.id, role)? {
        return Err(ApiError::new(StatusCode::CONFLICT, "last-owner", "A model keeps at least one owner"));
    }
    let was = app.store.role(id, &target.id)?;
    let word = |role: Option<Role>| role.map_or("none", role_name);
    let entry = AuditEntry::now(Event::RoleChanged, Some(&caller.id)).user(&target.id).model(id).with("role", word(role)).with("was", word(was));
    app.store.set_grant(id, &target.id, role, if was == role { &[] } else { std::slice::from_ref(&entry) })?;
    app.follow_role(&target.id, id).await;
    tracing::info!(by = %caller.id, model = %id, user = %target.id, ?role, "role changed");
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/models/{id}/grants/{username} {role}` (owner).
async fn set_grant(
    State(app): State<App>,
    Caller(user): Caller,
    Path((id, username)): Path<(String, String)>,
    Json(body): Json<GrantBody>,
) -> ApiResult<StatusCode> {
    change_grant(&app, &user, &id, &username, Some(body.role)).await
}

/// `DELETE /api/models/{id}/grants/{username}` (owner).
async fn remove_grant(State(app): State<App>, Caller(user): Caller, Path((id, username)): Path<(String, String)>) -> ApiResult<StatusCode> {
    change_grant(&app, &user, &id, &username, None).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthorView {
    id: String,
    name: String,
    /// n of "Former user #n" for a deleted account.
    former: Option<u64>,
}

/// The name for an author id in a history, also of a deleted account; `None` for an id nobody knows.
pub(crate) fn author_names(app: &App) -> ApiResult<impl Fn(&str) -> Option<(String, Option<u64>)>> {
    let (users, former) = (app.store.users()?, app.store.former_users()?);
    Ok(move |id: &str| {
        if let Some(u) = users.iter().find(|u| u.id == id) {
            return Some((u.name.clone(), None));
        }
        let n = former.iter().find(|(f, _)| *f == id)?.1;
        Some((format!("Former user #{n}"), Some(n)))
    })
}

/// `GET /api/models/{id}/authors` (any role): names for the author ids in the model's history.
async fn list_authors(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Json<Vec<AuthorView>>> {
    role_on(&app, &user, &id)?;
    let name = author_names(&app)?;
    let view = |id: String| name(&id).map(|(name, former)| AuthorView { id, name, former });
    Ok(Json(app.store.authors(&id)?.into_iter().filter_map(view).collect()))
}

// ───────────────────────── invite links (story 139) ─────────────────────────

/// How long an invite is valid unless its owner says otherwise.
pub const INVITE_DAYS: u32 = 7;
/// The longest an invite may be valid.
pub const MAX_INVITE_DAYS: u32 = 365;
pub(crate) const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InviteView {
    id: String,
    role: Role,
    created: i64,
    /// The name of the owner who made it.
    created_by: String,
    expires: i64,
    once: bool,
    uses: u64,
}

/// An invite just made: only this answer has its token.
#[derive(Debug, Serialize)]
struct NewInviteView {
    #[serde(flatten)]
    invite: InviteView,
    token: String,
    /// The link, relative to the web app's root. The token is in the fragment, which browsers send
    /// to nobody: it stays out of access logs and `Referer`.
    path: String,
}

/// The owner behind an invite, while they may still share the model: the links of an owner who lost
/// that role, or whose account is disabled or deleted, are dead.
fn inviter(app: &App, invite: &Invite) -> ApiResult<Option<User>> {
    let Some(user) = app.active_user(&invite.created_by)? else { return Ok(None) };
    Ok((app.access(&user, &invite.model)? == Some(Role::Owner)).then_some(user))
}

fn used_up(invite: &Invite) -> bool {
    invite.once && invite.uses > 0
}

fn invite_view(invite: &Invite, by: &User) -> InviteView {
    InviteView {
        id: invite.id.clone(),
        role: invite.role,
        created: invite.created,
        created_by: by.name.clone(),
        expires: invite.expires,
        once: invite.once,
        uses: invite.uses,
    }
}

/// `GET /api/models/{id}/invites` (owner): the links that still work.
async fn list_invites(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Json<Vec<InviteView>>> {
    owner_of(&app, &user, &id)?;
    let now = now_ms();
    let mut out = Vec::new();
    for invite in app.store.invites(&id)?.iter().filter(|i| i.expires > now && !used_up(i)) {
        if let Some(by) = inviter(&app, invite)? {
            out.push(invite_view(invite, &by));
        }
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewInvite {
    role: Role,
    days: Option<u32>,
    once: Option<bool>,
}

/// `POST /api/models/{id}/invites {role, days?, once?}` (owner) → `201`, the invite with its token.
async fn create_invite(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>, Json(body): Json<NewInvite>) -> ApiResult<Response> {
    owner_of(&app, &user, &id)?;
    if body.role == Role::Owner {
        return Err(ApiError::bad_request("a link gives the role editor or viewer"));
    }
    let days = body.days.unwrap_or(INVITE_DAYS);
    if !(1..=MAX_INVITE_DAYS).contains(&days) {
        return Err(ApiError::bad_request(format!("a link is valid for 1 to {MAX_INVITE_DAYS} days")));
    }
    let token = random_hex(32);
    let created = now_ms();
    let invite = Invite {
        id: format!("i-{}", random_hex(16)),
        model: id,
        role: body.role,
        token_hash: token_hash(&token),
        created,
        created_by: user.id.clone(),
        expires: created + i64::from(days) * DAY_MS,
        once: body.once.unwrap_or(true),
        uses: 0,
    };
    let entry = AuditEntry::now(Event::InviteCreated, Some(&user.id)).model(&invite.model).with("invite", &invite.id);
    let entry = entry.with("role", role_name(invite.role)).with("days", days).with("once", invite.once);
    app.store.create_invite(&invite, &[entry])?;
    tracing::info!(by = %user.id, model = %invite.model, invite = %invite.id, role = ?invite.role, days, once = invite.once, "invite created");
    let path = format!("m/{}#invite={token}", invite.model);
    Ok((StatusCode::CREATED, Json(NewInviteView { invite: invite_view(&invite, &user), token, path })).into_response())
}

/// `DELETE /api/models/{id}/invites/{invite}` (owner) → `204`: the link no longer works.
async fn revoke_invite(State(app): State<App>, Caller(user): Caller, Path((id, invite)): Path<(String, String)>) -> ApiResult<StatusCode> {
    owner_of(&app, &user, &id)?;
    app.store.delete_invite(&id, &invite, &[AuditEntry::now(Event::InviteRevoked, Some(&user.id)).model(&id).with("invite", &invite)])?;
    tracing::info!(by = %user.id, model = %id, invite, "invite revoked");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AcceptInvite {
    token: String,
}

/// `POST /api/models/{id}/invites/accept {token}` (signed in) → `200` and the model with the
/// caller's role. A caller who has that role or a higher one keeps it, and the link is not used up.
async fn accept_invite(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>, Json(body): Json<AcceptInvite>) -> ApiResult<Json<ModelView>> {
    // Unknown, revoked, for another model, or from someone who may no longer share: one answer.
    let invalid = || ApiError::new(StatusCode::NOT_FOUND, "invalid-invite", "This link is not valid");
    let used = || ApiError::new(StatusCode::GONE, "invite-used", "This link was already used");
    let invite = app.store.invite_by_token(&token_hash(&body.token))?.filter(|i| i.model == id).ok_or_else(invalid)?;
    let model = app.store.model(&id)?.ok_or_else(invalid)?;
    inviter(&app, &invite)?.ok_or_else(invalid)?;
    let view = |role: Role| Json(ModelView { id: model.id.clone(), name: model.name.clone(), created: model.created, role, repaired: vec![] });
    let rank = |role: Role| match role {
        Role::Owner => 2,
        Role::Editor => 1,
        Role::Viewer => 0,
    };
    if let Some(role) = app.access(&user, &id)?.filter(|r| rank(*r) >= rank(invite.role)) {
        return Ok(view(role));
    }
    if invite.expires <= now_ms() {
        return Err(ApiError::new(StatusCode::GONE, "invite-expired", "This link has expired"));
    }
    let entry = AuditEntry::now(Event::InviteAccepted, Some(&user.id)).model(&id).with("invite", &invite.id).with("role", role_name(invite.role));
    if used_up(&invite) || !app.store.use_invite(&invite.id, &user.id, &[entry])? {
        return Err(used());
    }
    app.follow_role(&user.id, &id).await;
    tracing::info!(user = %user.id, model = %id, invite = %invite.id, role = ?invite.role, "invite accepted");
    Ok(view(invite.role))
}
