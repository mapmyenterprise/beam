//! The public REST API, `/api/v1` (story 65): other programs read and change the models of this server. The guide
//! is `docs/api.md`, the description for machines `openapi.json` beside this file.
//!
//! - **Personal access tokens only** (`Authorization: Bearer beam_pat_…`), made and revoked in the web
//!   app. The session cookie does not count here, and a token does not count anywhere else: so no page
//!   of another site can use a visitor's session for this API, and a leaked token cannot make tokens,
//!   change passwords or share models. No CORS headers: a browser gives other sites nothing from here.
//! - **A token is never more than its user**: account and role are looked up for every request.
//! - **Errors are RFC 9457 problems** with a stable `code` ([`CODES`]). A model the user may not open
//!   is answered exactly as one that does not exist.
//! - **Bounded work**: lists come in pages, requests are counted per user, and what takes time runs on
//!   a copy of the model ([`crate::hub::ModelState`]) beside the people who edit, [`WORKERS`] at a time.
//! - **A change is worked out on such a copy** ([`Batch`]), and what it comes to goes through the model's
//!   actor as one command, as a script run in the browser does. If the model moved on meanwhile, it is worked
//!   out again, so the commands always meet the model as it is.
//! - **What changed** can be asked for (`transactions`) or listened to ([`events`]), from a [`Position`] on.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use archimate_core::batch::{Batch, Refusal, MAX_COMMANDS};
use archimate_core::compare::{compare, ObjectChange};
use archimate_core::edit::{specialization, Command, EditError, Editor, LoggedTransaction, Op, Patch};
use archimate_core::index::Indexed;
use archimate_core::listing::{concept_type, search_within, view_contents, Cursor, CursorError, OnView, Page};
use archimate_core::oef::{export_oef, OefExportOptions};
use archimate_core::query::{inspect_indexed, Hit, Ref, SearchQuery};
use archimate_core::sync::Role;
use archimate_core::validator::{self, new_issues};
use archimate_core::{archive, csv, tables, Model};
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, PathRejection};
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, MethodRouter};
use axum::Router;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::api::{attachment, author_names, models_of, now_ms, role_on, ApiError, ClientIp};
use crate::auth::{bearer, token_hash};
use crate::hub::{refusal_code, seed, HubError, ModelState, Write, Written};
use crate::store::{AccessToken, AnsweredRequest, ApiRequest, AuditEntry, Event, Scope, StoreError, User};
use crate::ws::{Bucket, COMMAND_BYTES};
use crate::App;

mod events;
pub mod mcp;

/// Reads that run at the same time on this server.
pub const WORKERS: usize = 4;
/// How long a request waits for one of them.
const PATIENCE: Duration = Duration::from_secs(10);
/// JSON of the entries of one page.
const PAGE_BYTES: usize = 1 << 20;
/// Entries of one page: what a client gets, and what it may ask for (NFR API-5).
const PAGE: usize = 100;
const MAX_PAGE: usize = 500;
/// Top-level folders in the description of a model (Archi has nine).
const FOLDERS: usize = 100;
/// `lastUsed` of a token is written at most this often.
const TOUCH_MS: i64 = 60 * 60 * 1000;
/// How long the commands of one request may run, together.
const WORK_TIME: Duration = Duration::from_secs(10);
/// How often a change is worked out again because someone else changed the model meanwhile.
const ATTEMPTS: usize = 5;
/// Changed objects and issues a dry run lists.
const SHOWN: usize = 500;
/// A name in the history, in bytes, as the core takes it.
const MAX_LABEL: usize = 200;
const MAX_TX: usize = 100;

// ───────────────────────── errors ─────────────────────────

/// Every code an error can have: what clients may rely on. (code, status, title)
pub const CODES: &[(&str, u16, &str)] = &[
    ("invalid-parameter", 400, "A parameter is wrong"),
    ("invalid-body", 400, "The body is not what this endpoint takes"),
    ("missing-token", 401, "An access token is needed"),
    ("invalid-token", 401, "The access token does not work"),
    ("token-expired", 401, "The access token has expired"),
    ("insufficient-scope", 403, "The access token may not do this"),
    ("forbidden", 403, "This user may only read the model"),
    ("not-found", 404, "Not found"),
    ("method-not-allowed", 405, "This method does not work here"),
    ("stale-cursor", 409, "The model changed between two pages"),
    ("unknown-version", 409, "The model has no such version yet"),
    ("model-changed", 409, "The model moved on"),
    ("tx-reused", 409, "This tx belongs to another change"),
    ("too-large", 413, "Too much at once"),
    ("unsupported-media-type", 415, "The body must be JSON"),
    ("invalid-command", 422, "The change is not possible"),
    ("rate-limit", 429, "Too many requests"),
    ("too-many-connections", 429, "Too many open streams"),
    ("internal", 500, "The server failed"),
    ("unavailable", 503, "Not available right now"),
];

#[derive(Debug)]
pub struct Problem {
    code: &'static str,
    detail: String,
    /// Seconds.
    retry_after: Option<u64>,
    /// More members of the problem.
    more: Map<String, Value>,
}

impl Problem {
    fn with(mut self, name: &str, value: impl Into<Value>) -> Problem {
        self.more.insert(name.into(), value.into());
        self
    }
}

type Res<T> = Result<T, Problem>;

/// `detail` never repeats what the client sent: a token may have ended up in the wrong place.
fn problem(code: &'static str, detail: impl Into<String>) -> Problem {
    Problem { code, detail: detail.into(), retry_after: None, more: Map::new() }
}

fn not_found(what: &str) -> Problem {
    problem("not-found", format!("There is no such {what}, or this token's user may not see it"))
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let (_, status, title) = CODES.iter().find(|(code, ..)| *code == self.code).copied().unwrap_or(("internal", 500, "The server failed"));
        let kind = format!("https://github.com/mapmyenterprise/beam-ea/blob/main/docs/api.md#{}", self.code);
        let mut body = json!({ "type": kind, "title": title, "status": status, "code": self.code, "detail": self.detail });
        body.as_object_mut().expect("an object").extend(self.more);
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut response = (status, [(CONTENT_TYPE, "application/problem+json")], body.to_string()).into_response();
        let headers = response.headers_mut();
        if let Some(seconds) = self.retry_after {
            headers.insert(RETRY_AFTER, seconds.into());
        }
        // RFC 6750 §3: without a token only the scheme.
        let challenge = match self.code {
            "missing-token" => "Bearer realm=\"beam\"",
            "invalid-token" | "token-expired" => "Bearer realm=\"beam\", error=\"invalid_token\"",
            "insufficient-scope" => "Bearer realm=\"beam\", error=\"insufficient_scope\"",
            _ => return response,
        };
        headers.insert(WWW_AUTHENTICATE, HeaderValue::from_static(challenge));
        response
    }
}

impl From<StoreError> for Problem {
    fn from(e: StoreError) -> Problem {
        tracing::error!(error = %e, "storage error");
        problem("internal", "The server could not read its storage")
    }
}

impl From<HubError> for Problem {
    fn from(e: HubError) -> Problem {
        tracing::warn!(error = %e, "model unavailable");
        Problem { retry_after: Some(10), ..problem("unavailable", "The model is not available right now") }
    }
}

/// What the shared checks of [`crate::api`] say.
impl From<ApiError> for Problem {
    fn from(e: ApiError) -> Problem {
        match e.status {
            StatusCode::NOT_FOUND => not_found("model"),
            _ => problem("internal", "The server could not read its storage"),
        }
    }
}

// ───────────────────────── who is asking, and for what ─────────────────────────

/// The user behind the request's access token, which may read.
struct Reader(User);

impl FromRequestParts<App> for Reader {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Res<Reader> {
        caller(parts, app, Scope::Read).await.map(|(user, _)| Reader(user))
    }
}

/// As [`Reader`], with the token.
struct TokenReader(User, AccessToken);

impl FromRequestParts<App> for TokenReader {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Res<TokenReader> {
        caller(parts, app, Scope::Read).await.map(|(user, token)| TokenReader(user, token))
    }
}

/// The user behind the request's access token, which may write.
struct Writer(User);

impl FromRequestParts<App> for Writer {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Res<Writer> {
        caller(parts, app, Scope::Write).await.map(|(user, _)| Writer(user))
    }
}

async fn caller(parts: &mut Parts, app: &App, needs: Scope) -> Res<(User, AccessToken)> {
    let Some(token) = bearer(&parts.headers) else {
        return Err(problem("missing-token", "Send a personal access token as 'Authorization: Bearer beam_pat_…'"));
    };
    let (user, token) = match token.map(|t| check_token(app, &token_hash(t), needs)) {
        Some(Ok(found)) => found,
        Some(Err(e)) if !matches!(e.code, "invalid-token" | "token-expired") => return Err(e),
        wrong => {
            // Tokens cannot be guessed. This only slows down a program that repeats a dead one, so
            // others behind the same address may go on with theirs.
            let Ok(ClientIp(ip)) = ClientIp::from_request_parts(parts, app).await;
            let from = ip.map_or("ip:?".into(), |ip| format!("ip:{ip}"));
            limited(app.api.requests.count(&from, app.config.login_failures_per_ip_per_minute))?;
            return Err(match wrong {
                Some(Err(e)) => e,
                _ => unknown_token(),
            });
        }
    };
    limited(app.api.requests.count(&format!("u:{}", user.id), app.config.api_requests_per_minute))?;
    Ok((user, token))
}

/// Mangled, revoked, or of a disabled account: one answer.
fn unknown_token() -> Problem {
    problem("invalid-token", "This access token is not valid: it is unknown or was revoked, or its account is disabled")
}

fn limited(count: Result<(), u64>) -> Res<()> {
    count.map_err(|seconds| Problem { retry_after: Some(seconds), ..problem("rate-limit", format!("Try again in {seconds} s")) })
}

/// The token with this hash, and its user, if it works for `needs` now.
fn check_token(app: &App, hash: &str, needs: Scope) -> Res<(User, AccessToken)> {
    let found = app.store.token_by_hash(hash)?.ok_or_else(unknown_token)?;
    let user = app.active_user(&found.user)?.ok_or_else(unknown_token)?;
    let now = now_ms();
    if found.expires <= now {
        return Err(problem("token-expired", "This access token has expired; make a new one in the web app"));
    }
    if !found.scopes.contains(&needs) {
        return Err(problem(
            "insufficient-scope",
            match needs {
                Scope::Read => "This access token does not have the scope model:read",
                Scope::Write => "This access token only reads: it does not have the scope model:write. Make one that may change models in the web app",
            },
        ));
    }
    if found.last_used.is_none_or(|t| now - t >= TOUCH_MS) {
        if let Err(e) = app.store.touch_token(&found.id, now) {
            tracing::warn!(token = %found.id, error = %e, "cannot note the use of an access token");
        }
    }
    Ok((user, found))
}

/// The query parameters of an endpoint.
trait Parameters: DeserializeOwned {
    const NAMES: &'static [&'static str];
}

struct Params<T>(T);

impl<T: Parameters> FromRequestParts<App> for Params<T> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _app: &App) -> Res<Params<T>> {
        Query::<T>::try_from_uri(&parts.uri).map(|Query(q)| Params(q)).map_err(|_| {
            problem("invalid-parameter", format!("A parameter is unknown, there twice, missing or malformed. This endpoint takes: {}", T::NAMES.join(", ")))
        })
    }
}

type Ids<T> = Result<Path<T>, PathRejection>;

fn ids<T>(path: Ids<T>) -> Res<T> {
    path.map(|Path(ids)| ids).map_err(|_| not_found("object"))
}

fn limit(asked: Option<usize>) -> Res<usize> {
    match asked.unwrap_or(PAGE) {
        n if (1..=MAX_PAGE).contains(&n) => Ok(n),
        _ => Err(problem("invalid-parameter", format!("limit is 1 to {MAX_PAGE}"))),
    }
}

// ───────────────────────── reading a model ─────────────────────────

/// Run `job`, which may take a while, on the blocking pool; only so many at a time.
async fn work<T: Send + 'static>(app: &App, job: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    let permit = match tokio::time::timeout(PATIENCE, app.api.work.clone().acquire_owned()).await {
        Ok(Ok(permit)) => permit,
        _ => return Err(Problem { retry_after: Some(5), ..problem("unavailable", "The server is busy with other requests") }),
    };
    let done = tokio::task::spawn_blocking(move || {
        // Held to the end of the work, also when the client is gone.
        let _permit = permit;
        job()
    });
    done.await.unwrap_or_else(|e| {
        tracing::error!(error = %e, "a request of /api/v1 failed");
        Err(problem("internal", "The server failed to answer this"))
    })
}

/// The model `id` as it is now, if `user` may read it.
async fn state(app: &App, user: &User, id: &str) -> Res<(Arc<ModelState>, String, Role)> {
    let (info, role) = role_on(app, user, id)?;
    Ok((app.hub.state(id).await?, info.name, role))
}

fn json_response(body: Vec<u8>) -> Response {
    ([(CONTENT_TYPE, "application/json")], body).into_response()
}

fn to_json(value: &Value) -> Res<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| problem("internal", "The server failed to write the answer"))
}

/// Answer with what `look` finds in the model, and the version it was found in.
async fn read(app: &App, user: &User, id: &str, look: impl FnOnce(&ModelState) -> Res<Map<String, Value>> + Send + 'static) -> Res<Response> {
    let (state, ..) = state(app, user, id).await?;
    let body = work(app, move || {
        let mut out = look(&state)?;
        out.insert("version".into(), state.version.into());
        to_json(&out.into())
    });
    Ok(json_response(body.await?))
}

fn cursor(text: Option<&str>, version: u64) -> Res<Cursor> {
    Cursor::read(text, version).map_err(|e| match e {
        CursorError::Stale => problem("stale-cursor", "The model changed since this cursor was made; begin again without a cursor"),
        CursorError::Malformed => problem("invalid-parameter", "cursor is the 'next' of the page before, with the same other parameters"),
    })
}

/// The fields that have a value.
fn fields(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(fields) => fields.into_iter().filter(|(_, v)| !v.is_null()).collect(),
        _ => Map::new(),
    }
}

fn tidy(value: Value) -> Value {
    fields(value).into()
}

/// `{id, type, name}`: how one object names another. A reference into nowhere has only the id.
fn named(at: Indexed, id: &str) -> Value {
    let kind = at.concept_type(id).or_else(|| at.diagram(id).map(|_| "view"));
    tidy(json!({ "id": id, "type": kind, "name": at.common(id).map(|c| c.name.as_deref().unwrap_or_default()) }))
}

// ───────────────────────── the endpoints ─────────────────────────

/// Every endpoint: its path below `/api/v1`, the query parameters of its `GET`, its handlers.
/// `openapi.json` describes the same ones (`tests/v1.rs`).
pub fn endpoints() -> Vec<(&'static str, &'static [&'static str], MethodRouter<App>)> {
    vec![
        ("/openapi.json", &[], get(openapi)),
        ("/models", ModelsQuery::NAMES, get(models)),
        ("/models/{model}", &[], get(model)),
        ("/models/{model}/objects", ObjectsQuery::NAMES, get(objects)),
        ("/models/{model}/objects/{object}", ObjectQuery::NAMES, get(object)),
        ("/models/{model}/views/{view}", ViewQuery::NAMES, get(view)),
        ("/models/{model}/export", ExportQuery::NAMES, get(export)),
        ("/models/{model}/transactions", TransactionsQuery::NAMES, get(transactions).post(change)),
        ("/models/{model}/events", events::EventsQuery::NAMES, get(events::events)),
    ]
}

pub fn routes(app: &App) -> Router<App> {
    let router = endpoints().into_iter().fold(Router::new(), |r, (path, _, handler)| r.route(path, handler));
    router
        .fallback(|| async { not_found("endpoint") })
        .method_not_allowed_fallback(|| async { problem("method-not-allowed", "This endpoint does not answer this method; the guide lists those it has") })
        .layer(DefaultBodyLimit::max(app.config.max_message_bytes))
        .layer(axum::middleware::map_response(|mut response: Response| async {
            response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }))
}

/// `GET /openapi.json`: the description of this API, for everyone.
async fn openapi() -> Response {
    ([(CONTENT_TYPE, "application/json")], include_str!("openapi.json")).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelsQuery {
    limit: Option<usize>,
    cursor: Option<String>,
}

impl Parameters for ModelsQuery {
    const NAMES: &'static [&'static str] = &["limit", "cursor"];
}

/// `GET /models`: the models the token's user can open. The cursor is the last model of the page before.
async fn models(State(app): State<App>, Reader(user): Reader, Params(q): Params<ModelsQuery>) -> Res<Response> {
    let limit = limit(q.limit)?;
    let all = models_of(&app, &user)?;
    let from = match q.cursor {
        None => 0,
        Some(last) => {
            1 + all.iter().position(|(m, _)| m.id == last).ok_or_else(|| problem("stale-cursor", "The list changed; begin again without a cursor"))?
        }
    };
    let page = &all[from..all.len().min(from + limit)];
    let next = page.last().filter(|_| from + page.len() < all.len()).map(|(m, _)| &m.id);
    let list: Vec<Value> = page.iter().map(|(m, role)| json!({ "id": m.id, "name": m.name, "created": m.created, "role": role })).collect();
    Ok(json_response(to_json(&tidy(json!({ "models": list, "total": all.len(), "next": next })))?))
}

/// `GET /models/{model}`.
async fn model(State(app): State<App>, Reader(user): Reader, id: Ids<String>) -> Res<Response> {
    let id = ids(id)?;
    let (info, role) = role_on(&app, &user, &id)?;
    read(&app, &user, &id, move |state| {
        let m = &state.model;
        let folders: Vec<Value> =
            m.folders.iter().take(FOLDERS).map(|f| json!({ "id": f.common.id, "name": f.common.name.as_deref().unwrap_or_default() })).collect();
        Ok(fields(json!({
            "id": info.id,
            "name": info.name,
            "created": info.created,
            "role": role,
            "purpose": m.purpose.as_deref().unwrap_or_default(),
            "elements": m.elements().count(),
            "relationships": m.relationships().count(),
            "views": m.diagrams().count(),
            "folders": folders,
        })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectsQuery {
    #[serde(rename = "type")]
    kind: Option<String>,
    q: Option<String>,
    property: Option<String>,
    folder: Option<String>,
    limit: Option<usize>,
    cursor: Option<String>,
}

impl Parameters for ObjectsQuery {
    const NAMES: &'static [&'static str] = &["type", "q", "property", "folder", "limit", "cursor"];
}

/// `GET /models/{model}/objects`: elements, relationships and views.
async fn objects(State(app): State<App>, Reader(user): Reader, id: Ids<String>, Params(q): Params<ObjectsQuery>) -> Res<Response> {
    let limit = limit(q.limit)?;
    // A group of types is a scope of the search, anything else must be a type of ArchiMate.
    let (scope, kind) = match q.kind.as_deref() {
        None => ("all", None),
        Some("element") => ("elements", None),
        Some("relationship") => ("relationships", None),
        Some("view") => ("views", None),
        Some(name) => {
            let kind = concept_type(name)
                .map_err(|_| problem("invalid-parameter", "type is element, relationship, view, or a type of ArchiMate such as BusinessActor or Serving"))?;
            ("all", Some(kind))
        }
    };
    let query = SearchQuery {
        text: q.q.unwrap_or_default(),
        in_name: q.property.is_none(),
        in_documentation: q.property.is_none(),
        in_properties: true,
        property_key: q.property,
        scope: scope.into(),
    };
    read(&app, &user, &ids(id)?, move |state| {
        let (at, cursor) = (state.indexed(), cursor(q.cursor.as_deref(), state.version)?);
        if q.folder.as_deref().is_some_and(|f| at.folder(f).is_none()) {
            return Err(not_found("folder"));
        }
        let hits = search_within(at, &query, kind, q.folder.as_deref());
        let page = cursor.page(&hits, limit, PAGE_BYTES, |h: &Hit| {
            let ends = at.relationship_ends(&h.id);
            tidy(json!({
                "id": h.id,
                "type": h.kind,
                "name": h.name,
                "folder": at.folder_path(&h.id).last().map(|f| &f.common.id),
                "source": ends.map(|(_, s, _)| named(at, s)),
                "target": ends.map(|(_, _, t)| named(at, t)),
            }))
        });
        let Page { entries, total, next } = page;
        Ok(fields(json!({ "objects": entries, "total": total, "next": next })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectQuery {
    limit: Option<usize>,
    cursor: Option<String>,
}

impl Parameters for ObjectQuery {
    const NAMES: &'static [&'static str] = &["limit", "cursor"];
}

/// `GET /models/{model}/objects/{object}`: everything about one object; its relationships in pages.
async fn object(State(app): State<App>, Reader(user): Reader, path: Ids<(String, String)>, Params(q): Params<ObjectQuery>) -> Res<Response> {
    let (model, id) = ids(path)?;
    let limit = limit(q.limit)?;
    read(&app, &user, &model, move |state| {
        let (at, cursor) = (state.indexed(), cursor(q.cursor.as_deref(), state.version)?);
        let i = inspect_indexed(at, &id).ok_or_else(|| not_found("object"))?;
        let folders = at.folder_path(&id);
        let end = |r: &Option<Ref>| r.as_ref().map(|r| named(at, &r.id));
        let page = cursor.page(
            &i.relations,
            limit,
            PAGE_BYTES,
            |r| json!({ "id": r.id, "type": r.kind, "name": r.name, "direction": r.direction, "other": named(at, &r.other.id) }),
        );
        let concept = matches!(i.category, "element" | "relationship");
        Ok(fields(json!({
            "id": i.id,
            "type": i.kind,
            "category": i.category,
            "name": i.name,
            "documentation": i.documentation,
            "properties": i.properties.iter()
                .map(|p| json!({ "key": p.key.as_deref().unwrap_or_default(), "value": p.value.as_deref().unwrap_or_default() }))
                .collect::<Vec<_>>(),
            "folder": folders.last().map(|f| &f.common.id),
            "path": folders.iter().map(|f| f.common.name.as_deref().unwrap_or_default()).collect::<Vec<_>>(),
            "source": end(&i.source),
            "target": end(&i.target),
            "specialization": specialization(at, &id).map(|(id, name)| json!({ "id": id, "name": name })),
            "purpose": i.purpose,
            "text": i.text,
            "viewpoint": i.viewpoint,
            "accessType": i.access_type.and_then(|a| ["write", "read", "access", "readwrite"].get(a as usize).copied()),
            "strength": i.strength,
            "directed": i.directed,
            "junctionType": i.junction_type,
            "views": concept.then(|| i.views.iter().map(|v| json!({ "id": v.id, "name": v.name })).collect::<Vec<_>>()),
            "relationships": concept.then_some(page.entries),
            "total": concept.then_some(page.total),
            "next": page.next,
        })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewQuery {
    limit: Option<usize>,
    cursor: Option<String>,
}

impl Parameters for ViewQuery {
    const NAMES: &'static [&'static str] = &["limit", "cursor"];
}

/// `GET /models/{model}/views/{view}`: what is on a view and where.
async fn view(State(app): State<App>, Reader(user): Reader, path: Ids<(String, String)>, Params(q): Params<ViewQuery>) -> Res<Response> {
    let (model, id) = ids(path)?;
    let limit = limit(q.limit.or(Some(MAX_PAGE)))?;
    read(&app, &user, &model, move |state| {
        let (at, cursor) = (state.indexed(), cursor(q.cursor.as_deref(), state.version)?);
        let view = at.diagram(&id).ok_or_else(|| not_found("view"))?;
        let page = cursor.page(&view_contents(view), limit, PAGE_BYTES, |x| match x {
            OnView::Figure(o, parent) => {
                let b = o.bounds.unwrap_or_default();
                let element = o.archimate_element.as_deref().map(|e| named(at, e));
                tidy(json!({
                    "id": o.common.id,
                    "type": o.kind,
                    "name": if element.is_some() { None } else { o.common.name.as_deref() },
                    "element": element,
                    "text": o.common.extra_children.iter().find(|n| n.name == "content").map(|n| &n.text),
                    // A reference to another view.
                    "view": o.common.extra_attrs.iter().find(|(k, _)| k == "model" && o.kind == "DiagramModelReference").map(|(_, v)| named(at, v)),
                    "inside": parent,
                    "bounds": { "x": b.x, "y": b.y, "width": b.width, "height": b.height },
                }))
            }
            OnView::Connection(c) => {
                let relationship = c.archimate_relationship.as_deref().map(|r| named(at, r));
                tidy(json!({
                    "id": c.common.id,
                    "type": c.kind,
                    "name": if relationship.is_some() { None } else { c.common.name.as_deref() },
                    "relationship": relationship,
                    "source": c.source,
                    "target": c.target,
                    "bendpoints": c.bendpoints.iter()
                        .map(|b| json!({ "startX": b.start_x, "startY": b.start_y, "endX": b.end_x, "endY": b.end_y }))
                        .collect::<Vec<_>>(),
                }))
            }
        });
        let (connections, figures): (Vec<Value>, Vec<Value>) = page.entries.into_iter().partition(|e| e.get("bendpoints").is_some());
        Ok(fields(json!({
            "id": view.common.id,
            "name": view.common.name.as_deref().unwrap_or_default(),
            "documentation": view.common.documentation.as_deref().unwrap_or_default(),
            "viewpoint": view.viewpoint.as_deref().unwrap_or_default(),
            "figures": figures,
            "connections": connections,
            "total": page.total,
            "next": page.next,
        })))
    })
    .await
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Archimate,
    Oef,
    Csv,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportQuery {
    format: Format,
}

impl Parameters for ExportQuery {
    const NAMES: &'static [&'static str] = &["format"];
}

/// `GET /models/{model}/export?format=`: the whole model as a file, its version in `X-Beam-Version`.
async fn export(State(app): State<App>, TokenReader(user, token): TokenReader, id: Ids<String>, Params(q): Params<ExportQuery>) -> Res<Response> {
    let id = ids(id)?;
    let (state, name, _) = state(&app, &user, &id).await?;
    let version = state.version;
    let (extension, kind) = match q.format {
        Format::Archimate => ("archimate", "application/octet-stream"),
        Format::Oef => ("xml", "application/xml"),
        Format::Csv => ("zip", "application/zip"),
    };
    let file = work(&app, move || {
        Ok(match q.format {
            Format::Archimate => archive::save(&state.model),
            Format::Oef => export_oef(&state.model, &OefExportOptions { folders: true, lang: None }).into_bytes(),
            Format::Csv => {
                let files: Vec<_> = csv::export_csv(&state.model, &csv::CsvOptions::default()).into_iter().map(|(n, text)| (n, text.into_bytes())).collect();
                tables::zip_files(&files)
            }
        })
    })
    .await?;
    tracing::info!(user = %user.id, model = %id, version, extension, "model exported over the API");
    let entry = AuditEntry::now(Event::ModelExported, Some(&user.id)).model(&id);
    app.note(entry.with("version", version).with("format", extension).with("token", token.id)).await;
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(kind)),
            (CONTENT_DISPOSITION, attachment(&name, extension)),
            (HeaderName::from_static("x-beam-version"), version.into()),
        ],
        file,
    )
        .into_response())
}

/// A place in the history of a model, `<version>-<mark>`. The mark tells the transaction that made the version
/// from any other that ever had its number (`Applied::mark`): after a backup was restored, the same numbers come
/// again. A version alone is good, too, and cannot tell.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
struct Position {
    version: u64,
    mark: Option<String>,
}

/// Hexadecimal digits of a mark.
const MARK: usize = 16;

impl TryFrom<String> for Position {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Position, &'static str> {
        let (version, mark) = match text.split_once('-') {
            Some((version, mark)) => (version, Some(mark)),
            None => (&*text, None),
        };
        let good = |m: &str| m.len() == MARK && m.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        match version.parse() {
            Ok(version) if mark.is_none_or(good) => Ok(Position { version, mark: mark.map(String::from) }),
            _ => Err("no position"),
        }
    }
}

impl std::fmt::Display for Position {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.mark {
            Some(mark) => write!(f, "{}-{mark}", self.version),
            None => write!(f, "{}", self.version),
        }
    }
}

impl Position {
    /// After the transaction `t`. A hash, because clients choose the ids of transactions.
    fn after(t: &LoggedTransaction) -> Position {
        let mut mark = token_hash(&t.mark());
        mark.truncate(MARK);
        Position { version: t.seq, mark: Some(mark) }
    }

    /// This place with its mark, if the history of `model`, which is at `version`, has it.
    fn find(&self, app: &App, model: &str, version: u64) -> Res<Position> {
        Ok(self.page(app, model, version, 0)?.0)
    }

    /// As [`Position::find`], and at most `limit` transactions after it. One look into the store, which for the
    /// file store means reading the whole log.
    fn page(&self, app: &App, model: &str, version: u64, limit: usize) -> Res<(Position, Vec<LoggedTransaction>)> {
        // Without this a client that kept its version over a restored backup would wait and then miss changes.
        if self.version > version {
            return Err(problem("unknown-version", format!("The model is at version {version}. If it was ahead before, read it again as a whole")));
        }
        // Version 0 is the uploaded file, in every history.
        let (here, page) = match self.version.checked_sub(1) {
            None => {
                let page = if limit == 0 { Vec::new() } else { app.store.transactions_page(model, 0, limit)? };
                (Some(Position { version: 0, mark: None }), page)
            }
            Some(before) => {
                // The one that made this version, and what comes after it.
                let mut page = app.store.transactions_page(model, before, limit + 1)?.into_iter();
                (page.next().filter(|t| t.seq == self.version).map(|t| Position::after(&t)), page.collect())
            }
        };
        here.filter(|here| self.mark.is_none() || *here == *self)
            .map(|here| (here, page))
            .ok_or_else(|| problem("unknown-version", "The model has another history now, as after a backup was restored. Read it again as a whole"))
    }
}

/// One change, as `/transactions` and `/events` give it.
fn transaction(t: &LoggedTransaction, name: impl Fn(&str) -> Option<(String, Option<u64>)>) -> Value {
    tidy(json!({
        "version": t.seq,
        "position": Position::after(t).to_string(),
        "id": t.id,
        "time": t.time,
        "author": tidy(json!({ "id": t.author, "name": name(&t.author).map(|(name, _)| name) })),
        "label": t.label,
        "kind": t.kind,
        "of": t.of,
        "restores": t.restores,
        "ops": t.ops,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransactionsQuery {
    since: Position,
    limit: Option<usize>,
}

impl Parameters for TransactionsQuery {
    const NAMES: &'static [&'static str] = &["since", "limit"];
}

/// `GET /models/{model}/transactions?since=`: what changed after a version or position, oldest first.
async fn transactions(State(app): State<App>, Reader(user): Reader, id: Ids<String>, Params(q): Params<TransactionsQuery>) -> Res<Response> {
    let id = ids(id)?;
    let limit = limit(q.limit)?;
    role_on(&app, &user, &id)?;
    let version = app.hub.version(&id).await?;
    let store = app.clone();
    let body = work(&app, move || {
        let name = author_names(&store)?;
        let (mut next, page) = q.since.page(&store, &id, version, limit)?;
        let (mut list, mut size) = (Vec::new(), 0);
        for t in &page {
            let entry = transaction(t, &name);
            size += entry.to_string().len();
            if size > PAGE_BYTES && !list.is_empty() {
                break;
            }
            next = Position::after(t);
            list.push(entry);
        }
        to_json(&json!({
            "transactions": list,
            "next": next.version,
            "position": next.to_string(),
            "more": next.version < version,
            "version": version,
        }))
    });
    Ok(json_response(body.await?))
}

// ───────────────────────── changing a model ─────────────────────────

/// The body of `POST /models/{model}/transactions`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Change {
    /// The client's id for this change; needed unless it is a dry run.
    tx: Option<String>,
    label: String,
    commands: Vec<Map<String, Value>>,
    base: Option<u64>,
    /// With `base`: only if the model is still at that version. That is the default.
    strict: Option<bool>,
    #[serde(default)]
    dry_run: bool,
    /// Only over MCP: what the client was shown before.
    #[serde(skip)]
    shown: Option<Shown>,
}

/// A change that was worked out before and may only be made if it still comes to the same.
struct Shown {
    /// The ids the commands create come from it.
    seed: u64,
    /// See [`effect`].
    effect: String,
}

/// What a change did.
struct Made {
    version: u64,
    label: String,
    created: BTreeMap<String, String>,
}

/// A text for a problem without anything that looks like an access token.
fn without_tokens(text: &str) -> String {
    let mut parts = text.split("beam_pat_");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        out.push_str("beam_pat_…");
        out.push_str(part.trim_start_matches(|c: char| c.is_ascii_alphanumeric()));
    }
    out
}

fn refused_command(place: usize, r: &Refusal) -> Problem {
    let detail = format!("Command {place}: {} Nothing was changed.", without_tokens(&r.message));
    problem("invalid-command", detail).with("command", place).with("reason", r.error.as_ref().map_or("malformed".into(), refusal_code))
}

/// The commands together were refused.
fn refused_change(e: &EditError) -> Problem {
    let what = match e {
        EditError::Empty => "These commands together change nothing".to_string(),
        e => without_tokens(&e.to_string()),
    };
    problem("invalid-command", format!("{what}. Nothing was changed.")).with("reason", refusal_code(e))
}

fn too_large(what: String) -> Problem {
    problem("too-large", what)
}

impl Change {
    /// The body, and what is asked for as a hash.
    fn read(body: &[u8]) -> Res<(Change, String)> {
        // Serde's own message may repeat what was sent.
        let mut change: Change = serde_json::from_slice(body).map_err(|e| {
            problem(
                "invalid-body",
                format!(
                    "Line {}, column {}: the body is an object with tx, label and commands (objects), and if you like base, strict and dryRun; nothing else",
                    e.line(),
                    e.column()
                ),
            )
        })?;
        change.label = change.label.trim().to_string();
        let wrong = |what: String| Err(problem("invalid-body", what));
        if change.label.is_empty() || change.label.len() > MAX_LABEL || change.label.chars().any(char::is_control) {
            return wrong(format!("label is the name of the change in the history: one line of 1 to {MAX_LABEL} bytes"));
        }
        let usable = |tx: &String| (1..=MAX_TX).contains(&tx.len()) && tx.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c));
        match &change.tx {
            Some(tx) if !usable(tx) => return wrong(format!("tx is 1 to {MAX_TX} letters, digits and - _ . :")),
            None if !change.dry_run => {
                return wrong("tx is missing: an id of your own for this change, so that the same request again does not change the model twice".into())
            }
            _ => {}
        }
        if change.commands.is_empty() {
            return wrong("commands is empty".into());
        }
        if change.commands.len() > MAX_COMMANDS {
            return Err(too_large(format!("At most {MAX_COMMANDS} commands in one request; send the change in parts")));
        }
        if change.strict == Some(true) && change.base.is_none() {
            return wrong("strict needs base, the version of the model the commands were made for".into());
        }
        let hash = change.hash();
        Ok((change, hash))
    }

    /// What is asked for. Not `base` and the like: they say when it may be done.
    fn hash(&self) -> String {
        token_hash(&json!([self.label, self.commands]).to_string())
    }

    fn check_version(&self, now: u64) -> Res<()> {
        match self.base {
            Some(base) if base > now => {
                Err(problem("unknown-version", format!("The model is at version {now}. If it was ahead before, read it again as a whole")).with("version", now))
            }
            Some(base) if base < now && self.strict != Some(false) => Err(problem(
                "model-changed",
                format!("The model is at version {now}, the commands were made for {base}. Look at what changed and send them again, or leave out base"),
            )
            .with("version", now)),
            _ => Ok(()),
        }
    }

    /// Run the commands on a copy of the model.
    fn attempt(&self, state: &ModelState) -> Res<Batch> {
        let began = Instant::now();
        let mut batch = Batch::new(state.model.clone(), self.shown.as_ref().map_or_else(seed, |s| s.seed), true);
        for (i, command) in self.commands.iter().enumerate() {
            if began.elapsed() > WORK_TIME {
                return Err(too_large(format!("The commands take longer than {} s; send the change in parts", WORK_TIME.as_secs())));
            }
            batch.run(command.clone()).map_err(|r| refused_command(i + 1, &r))?;
        }
        Ok(batch)
    }

    /// What the commands come to, as the one command for the model's actor.
    fn command(&self, state: &ModelState, batch: &Batch, limit: usize) -> Res<Command> {
        let patch = Patch::between(&state.model, batch.model());
        if patch.ops.is_empty() {
            return Err(refused_change(&EditError::Empty));
        }
        let command = Command::ApplyPatch { label: self.label.clone(), patch };
        // As for a change of a connection: everyone who has the model open gets it.
        let size = serde_json::to_vec(&command).map_or(usize::MAX, |c| c.len());
        if size > limit {
            return Err(too_large(format!("The change is too large for one transaction ({size} bytes, at most {limit}); send it in parts")));
        }
        Ok(command)
    }

    /// The actor's checks, before there is anything for it to do.
    fn check(state: &ModelState, command: Command) -> Res<()> {
        Editor::new(state.model.clone(), 1).execute(command).map(|_| ()).map_err(|e| refused_change(&e))
    }

    /// What would change, and what the validator says about it.
    fn preview(&self, state: &ModelState, batch: &Batch, command: Command) -> Res<Value> {
        let (before, after) = (&state.model, batch.model());
        // What passes here also passes there.
        Change::check(state, command)?;
        let c = compare(before, after, true);
        let (old, new) = (validator::validate(before), validator::validate(after));
        let (found, solved) = (new_issues(&old, &new), new_issues(&new, &old).len());
        let issue = |i: &&validator::ValidationIssue| json!({ "severity": i.severity, "check": i.name, "object": i.object, "issue": i.description });
        let mut size = 0;
        let mut changes = Vec::new();
        for entry in c.changes.iter().take(SHOWN).map(change_entry) {
            size += entry.to_string().len();
            if size > PAGE_BYTES && !changes.is_empty() {
                break;
            }
            changes.push(entry);
        }
        Ok(json!({
            "dryRun": true,
            "version": state.version,
            "label": self.label,
            "counts": c.counts.iter()
                .map(|n| json!({ "object": n.object, "added": n.added, "removed": n.removed, "changed": n.changed, "moved": n.moved }))
                .collect::<Vec<_>>(),
            "changes": changes,
            "totalChanges": c.changes.len(),
            "newIssues": found.iter().take(SHOWN).map(issue).collect::<Vec<_>>(),
            "totalNewIssues": found.len(),
            "solvedIssues": solved,
        }))
    }
}

fn change_entry(o: &ObjectChange) -> Value {
    let state = o.after.as_ref().or(o.before.as_ref());
    tidy(json!({
        "id": o.id,
        "object": o.object,
        "change": o.change,
        "type": state.and_then(|s| s.kind.as_deref()),
        "name": state.and_then(|s| s.name.as_deref()),
        "view": state.and_then(|s| s.view.as_deref()),
        "fields": o.fields.iter()
            .map(|f| tidy(json!({ "field": f.field, "key": f.key, "before": f.before, "after": f.after })))
            .collect::<Vec<_>>(),
    }))
}

/// May `user` change the model, as the account and the role are now?
fn may_write(app: &App, user: &User, id: &str) -> Res<()> {
    let user = app.active_user(&user.id)?.ok_or_else(unknown_token)?;
    match role_on(app, &user, id)?.1 {
        Role::Viewer => Err(problem("forbidden", "You are a viewer of this model. An owner of the model can make you an editor")),
        Role::Editor | Role::Owner => Ok(()),
    }
}

/// What a request did that was carried out before, if this is the same one.
fn answered(app: &App, user: &User, id: &str, tx: &str, hash: &str) -> Res<Option<Made>> {
    match app.store.answered(id, tx)? {
        None => Ok(None),
        Some(AnsweredRequest { version, author, label, request }) if author == user.id && request.hash == hash => {
            Ok(Some(Made { version, label, created: request.created }))
        }
        Some(_) => Err(tx_reused()),
    }
}

fn tx_reused() -> Problem {
    problem(
        "tx-reused",
        "There is a transaction with this tx in the model, and it is another one. Every change needs a tx of its own; only a repeated request has the same",
    )
}

/// `POST /models/{model}/transactions`: change the model, all or nothing, as one transaction.
async fn change(State(app): State<App>, Writer(user): Writer, id: Ids<String>, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Res<Response> {
    let id = ids(id)?;
    may_write(&app, &user, &id)?;
    let kind = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).and_then(|v| v.split(';').next()).unwrap_or_default();
    if !kind.trim().eq_ignore_ascii_case("application/json") {
        return Err(problem("unsupported-media-type", "Send the body as 'Content-Type: application/json'"));
    }
    let limit = app.config.max_message_bytes;
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => too_large(format!("A request has at most {limit} bytes; send the change in parts")),
        _ => problem("invalid-body", "The body did not arrive as a whole"),
    })?;
    let size = body.len();
    let (change, hash) = work(&app, move || Change::read(&body).map(|c| (Arc::new(c.0), c.1))).await?;

    if change.dry_run {
        let state = app.hub.state(&id).await?;
        change.check_version(state.version)?;
        let preview = work(&app, move || {
            let batch = change.attempt(&state)?;
            let command = change.command(&state, &batch, limit)?;
            to_json(&change.preview(&state, &batch, command)?)
        });
        return Ok(json_response(preview.await?));
    }
    let tx = change.tx.clone().unwrap_or_default();
    let made = carry_out(&app, &user, &id, change, hash, size).await?;
    Ok(json_response(to_json(&json!({ "tx": tx, "version": made.version, "label": made.label, "created": made.created }))?))
}

/// The hash of what a change comes to: what it does, and what would take it back. Without the second a name that somebody
/// else changed meanwhile would be overwritten without a word. The place in a folder or among the figures does not
/// count: it is another one as soon as somebody adds something there, too.
fn effect(before: &Model, after: &Model) -> String {
    let ops = |from, to| {
        let mut ops = Patch::between(from, to).ops;
        for op in &mut ops {
            match op {
                Op::InsertItem { index, .. } | Op::InsertObject { index, .. } | Op::InsertFolder { index, .. } | Op::InsertProfile { index, .. } => {
                    *index = None
                }
                Op::InsertConnection { index, target_index, .. } => (*index, *target_index) = (None, None),
                _ => {}
            }
        }
        ops
    };
    token_hash(&serde_json::to_string(&[ops(before, after), ops(after, before)]).unwrap_or_default())
}

/// Make the change, which came with `size` bytes, or find that it was made before. The caller looked whether `user` may write.
async fn carry_out(app: &App, user: &User, id: &str, change: Arc<Change>, hash: String, size: usize) -> Res<Made> {
    let limit = app.config.max_message_bytes;
    let (tx, commands) = (change.tx.clone().unwrap_or_default(), change.commands.len());
    let over = if change.shown.is_some() { "MCP" } else { "the API" };
    // As many commands as a connection may send.
    let rate = app.config.submits_per_second;
    let allowed = {
        let mut buckets = app.api.commands.lock().unwrap_or_else(|e| e.into_inner());
        buckets.entry(user.id.clone()).or_insert_with(|| Bucket::new(rate)).take(commands.max(size.div_ceil(COMMAND_BYTES)))
    };
    if !allowed {
        return Err(Problem { retry_after: Some(1), ..problem("rate-limit", format!("More than {rate} commands per second; try again in 1 s")) });
    }

    let only_removes = change.commands.iter().all(|c| c.get("type").and_then(Value::as_str).is_some_and(|t| t.starts_with("delete")));
    let busy = |detail: &str| Problem { retry_after: Some(5), ..problem("unavailable", detail) };
    let Ok(_writing) = tokio::time::timeout(PATIENCE, app.api.writing.lock()).await else {
        return Err(busy("The server is busy with other changes. Send the same request again"));
    };
    for _ in 0..ATTEMPTS {
        let state = app.hub.state(id).await?;
        // After the state: what is stored later than this look has made the state an old one.
        let (store, who, model, key, same) = (app.clone(), user.clone(), id.to_string(), tx.clone(), hash.clone());
        if let Some(done) = work(app, move || answered(&store, &who, &model, &key, &same)).await? {
            return Ok(done);
        }
        change.check_version(state.version)?;
        let (base, asked) = (state.version, change.clone());
        let (command, created) = work(app, move || {
            let batch = asked.attempt(&state)?;
            let command = asked.command(&state, &batch, limit)?;
            if asked.shown.as_ref().is_some_and(|s| s.effect != effect(&state.model, batch.model())) {
                return Err(problem("model-changed", "Others changed what this change is about since it was proposed. Nothing was changed"));
            }
            Ok((command, batch.created().clone()))
        })
        .await?;
        // That took a moment.
        may_write(app, user, id)?;
        let request = ApiRequest { hash: hash.clone(), created: created.clone() };
        match app.hub.write(id, Write { author: user.id.clone(), tx: tx.clone(), base, command, only_removes, request }).await? {
            Written::Done(version) => {
                tracing::info!(user = %user.id, model = %id, version, commands, "model changed over {over}");
                return Ok(Made { version, label: change.label.clone(), created });
            }
            Written::Moved => continue,
            Written::Taken => return Err(tx_reused()),
            Written::Refused(e) => return Err(refused_change(&e)),
        }
    }
    Err(busy("Others change this model all the time. Send the same request again"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_no_token() {
        let token = format!("beam_pat_{}", "0a".repeat(32));
        assert_eq!(without_tokens(&format!("not found: {token}. Or '{token}'?")), "not found: beam_pat_…. Or 'beam_pat_…'?");
        assert_eq!(without_tokens("not found: id-1"), "not found: id-1");
    }
}
