//! The REST API under `/api` (backlog 69, 70, 71; `docs/operations/server.md` lists it).
//!
//! JSON in camelCase; errors are `{ "error": "<code>", "message": "…" }` with a fitting status.
//! Every request that changes something must come without an `Origin` (not a browser) or with an
//! allowed one (NFR SEC-6); the session cookie is `SameSite=Lax` besides.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

use archimate_core::archive;
use archimate_core::sync::Role;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, SET_COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::{random_hex, Passwords};
use crate::hub::HubError;
use crate::store::{ModelInfo, StoreError, User};
use crate::{ws, App};

// ───────────────────────── errors ─────────────────────────

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError { status, code, message: message.into() }
    }

    fn unauthenticated() -> ApiError {
        ApiError::new(StatusCode::UNAUTHORIZED, "unauthenticated", "Sign in first")
    }

    fn forbidden(message: &str) -> ApiError {
        ApiError::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    fn not_found(what: &str) -> ApiError {
        ApiError::new(StatusCode::NOT_FOUND, "not-found", format!("No such {what}"))
    }

    fn bad_request(message: impl Into<String>) -> ApiError {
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

type ApiResult<T> = Result<T, ApiError>;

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
        tracing::warn!(path = %request.uri().path(), origin = ?request.headers().get(axum::http::header::ORIGIN), "request from a foreign origin refused");
        return ApiError::new(StatusCode::FORBIDDEN, "origin", "This origin may not change anything").into_response();
    }
    let mut response = next.run(request).await;
    response.headers_mut().entry(CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

pub fn routes(app: &App) -> Router<App> {
    Router::new()
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/users", get(list_users).post(create_user))
        .route("/models", get(list_models).post(upload_model).layer(DefaultBodyLimit::max(app.config.max_upload_bytes)))
        .route("/models/{id}", get(model_info))
        .route("/models/{id}/file", get(download))
        .route("/models/{id}/grants", get(list_grants))
        .route("/models/{id}/grants/{username}", put(set_grant).delete(remove_grant))
        .route("/models/{id}/ws", get(ws::upgrade))
        .fallback(|| async { ApiError::not_found("endpoint") })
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

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
}

fn invalid_credentials() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "invalid-credentials", "Wrong user name or password")
}

/// `POST /api/login {username, password}` → the user and a new session cookie. Unknown name and
/// wrong password give the same answer in the same time; too many failures give `429`.
async fn login(State(app): State<App>, ClientIp(ip): ClientIp, headers: HeaderMap, Json(body): Json<LoginBody>) -> ApiResult<Response> {
    let username = body.username.trim().to_lowercase();
    if !app.limiter.allowed(&username, ip) {
        tracing::warn!(username, ?ip, "sign-in refused: too many failures");
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too-many-attempts", "Too many failed sign-ins; try again in a minute"));
    }
    let user = app.store.user_by_name(&username)?;
    let hash = user.as_ref().and_then(|u| u.password_hash.clone());
    let password = body.password;
    let checker = app.clone();
    let ok = password.len() <= crate::auth::MAX_PASSWORD
        && tokio::task::spawn_blocking(move || checker.passwords.verify(&password, hash.as_deref())).await.unwrap_or(false);
    let Some(user) = user.filter(|_| ok) else {
        app.limiter.failed(&username, ip);
        tracing::info!(username, ?ip, "sign-in failed");
        return Err(invalid_credentials());
    };
    // A new session for every sign-in; the one the browser had ends.
    if let Some(old) = app.sessions.token(&headers) {
        app.sessions.remove(&old);
    }
    let token = app.sessions.create(&user.id);
    tracing::info!(user = %user.id, ?ip, "signed in");
    Ok(([(SET_COOKIE, app.sessions.set_cookie(&token))], Json(UserView::from(&user))).into_response())
}

/// `POST /api/logout`: the session ends on the server and the cookie is removed.
async fn logout(State(app): State<App>, headers: HeaderMap) -> Response {
    if let Some(token) = app.sessions.token(&headers) {
        app.sessions.remove(&token);
    }
    (StatusCode::NO_CONTENT, [(SET_COOKIE, app.sessions.clear_cookie())]).into_response()
}

/// `GET /api/me`: who is signed in.
async fn me(Caller(user): Caller) -> Json<UserView> {
    Json(UserView::from(&user))
}

/// `GET /api/users` (admin).
async fn list_users(State(app): State<App>, Caller(user): Caller) -> ApiResult<Json<Vec<UserView>>> {
    if !user.admin {
        return Err(ApiError::forbidden("Only an administrator can list users"));
    }
    Ok(Json(app.store.users()?.iter().map(UserView::from).collect()))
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

/// Create an account (with its password hashed).
pub async fn new_user(app: &App, username: &str, password: String, name: Option<String>, admin: bool) -> ApiResult<User> {
    let username = username.trim().to_lowercase();
    check_username(&username).map_err(ApiError::bad_request)?;
    Passwords::check_new(&password).map_err(ApiError::bad_request)?;
    let hasher = app.clone();
    let hash = tokio::task::spawn_blocking(move || hasher.passwords.hash(&password))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()))?
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e))?;
    let user = User {
        id: format!("u-{}", random_hex(16)),
        name: name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| username.clone()),
        username,
        admin,
        created: now_ms(),
        password_hash: Some(hash),
    };
    app.store.create_user(&user)?;
    Ok(user)
}

/// `POST /api/users {username, password, name?, admin?}` (admin) → `201` and the user.
async fn create_user(State(app): State<App>, Caller(caller): Caller, Json(body): Json<NewUser>) -> ApiResult<Response> {
    if !caller.admin {
        return Err(ApiError::forbidden("Only an administrator can create users"));
    }
    let user = new_user(&app, &body.username, body.password, body.name, body.admin).await?;
    tracing::info!(admin = %caller.id, user = %user.id, username = %user.username, "user created");
    Ok((StatusCode::CREATED, Json(UserView::from(&user))).into_response())
}

// ───────────────────────── models ─────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelView {
    id: String,
    name: String,
    created: i64,
    role: Role,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The caller's role on `id`; `404` if the model is unknown or they have none.
fn role_on(app: &App, user: &User, id: &str) -> ApiResult<(ModelInfo, Role)> {
    let model = app.store.model(id)?.ok_or_else(|| ApiError::not_found("model"))?;
    let role = app.access(user, id)?.ok_or_else(|| ApiError::not_found("model"))?;
    Ok((model, role))
}

/// `GET /api/models`: the models the caller can open (an administrator: all).
async fn list_models(State(app): State<App>, Caller(user): Caller) -> ApiResult<Json<Vec<ModelView>>> {
    let models = app.store.models()?;
    let out = if user.admin {
        models.into_iter().map(|m| ModelView { id: m.id, name: m.name, created: m.created, role: Role::Owner }).collect()
    } else {
        let grants = app.store.grants_of(&user.id)?;
        models
            .into_iter()
            .filter_map(|m| {
                let role = grants.iter().find(|(id, _)| *id == m.id)?.1;
                Some(ModelView { id: m.id, name: m.name, created: m.created, role })
            })
            .collect()
    };
    Ok(Json(out))
}

#[derive(Deserialize)]
struct UploadQuery {
    name: Option<String>,
}

/// `POST /api/models?name=…` with an `.archimate` file (plain XML or Archi's ZIP) as the body:
/// a new shared model at version 0, the caller its owner → `201` and the model.
async fn upload_model(State(app): State<App>, Caller(user): Caller, Query(q): Query<UploadQuery>, body: Bytes) -> ApiResult<Response> {
    if body.is_empty() {
        return Err(ApiError::bad_request("The body must be an .archimate file"));
    }
    let parsed = tokio::task::spawn_blocking(move || archive::load(&body).map(|m| (m.common.name.clone(), archive::save_with_all_images(&m))))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()))?;
    let (model_name, file) = parsed.map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid-model", format!("Not an Archi model: {e}")))?;
    let name =
        q.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).or(model_name.filter(|n| !n.is_empty())).unwrap_or_else(|| "Untitled model".into());
    let info = ModelInfo { id: format!("m-{}", random_hex(16)), name, created: now_ms(), created_by: user.id.clone() };
    app.store.create_model(&info, &user.id, &file)?;
    tracing::info!(user = %user.id, model = %info.id, bytes = file.len(), "model uploaded");
    Ok((StatusCode::CREATED, Json(ModelView { id: info.id, name: info.name, created: info.created, role: Role::Owner })).into_response())
}

/// `GET /api/models/{id}`.
async fn model_info(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Json<ModelView>> {
    let (m, role) = role_on(&app, &user, &id)?;
    Ok(Json(ModelView { id: m.id, name: m.name, created: m.created, role }))
}

/// `GET /api/models/{id}/file`: the current model as Archi saves it (`X-Beam-Version` names
/// its version).
async fn download(State(app): State<App>, Caller(user): Caller, Path(id): Path<String>) -> ApiResult<Response> {
    let (m, _) = role_on(&app, &user, &id)?;
    let (version, file) = app.hub.file(&id).await?;
    let safe: String = m.name.chars().map(|c| if c.is_ascii_alphanumeric() || " .-_()".contains(c) { c } else { '_' }).collect();
    let disposition = format!("attachment; filename=\"{}.archimate\"", safe.trim());
    tracing::info!(user = %user.id, model = %id, version, "model downloaded");
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
            (CONTENT_DISPOSITION, HeaderValue::from_str(&disposition).unwrap_or(HeaderValue::from_static("attachment"))),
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
    app.store.set_grant(id, &target.id, role)?;
    app.hub.set_role(id, &target.id, role).await;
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
