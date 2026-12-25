//! The audit log (story 74): writing it, keeping it for `audit_keep_days`, and reading it as an administrator.
//! What an entry holds is in [`crate::store::AuditEntry`].
//!
//! What happens when an entry cannot be written:
//! - **A change of accounts or access does not happen either**: both are one write to the store.
//! - **What changes nothing goes on** (signing in and out, downloads, exports, backups): with a full disk people
//!   must still get at their models, and an administrator at this server. The entry is an `ERROR` in the
//!   server's log instead, a metric counts it, and administrators see it in the app.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{attachment, author_names, now_ms, ApiError, ApiResult, Caller, DAY_MS};
use crate::store::{AuditEntry, AuditFilter, AuditRecord, Event, StoreError};
use crate::{metrics, App};

/// Failed sign-ins with an entry of their own, per minute on the whole server; the others are only counted.
/// Anyone can cause them, and nobody shall fill the disk that way.
const FAILED_PER_MINUTE: u32 = 20;
const MINUTE: Duration = Duration::from_secs(60);
/// Entries of one answer: what a client gets, and what it may ask for.
const PAGE: usize = 100;
const MAX_PAGE: usize = 500;
/// Entries of one export, and how many are read at a time.
pub const MAX_EXPORT: usize = 100_000;
const CHUNK: usize = 5_000;

/// What the server remembers about writing the log.
#[derive(Default)]
pub struct Audit {
    failed_sign_ins: Mutex<Gate>,
    /// Milliseconds since 1970: when an entry could last not be written, since this server started.
    lost: Mutex<Option<i64>>,
}

#[derive(Default)]
struct Gate {
    since: Option<Instant>,
    noted: u32,
    left_out: u64,
}

impl Gate {
    fn over(&self, now: Instant) -> bool {
        self.since.is_none_or(|t| now.duration_since(t) >= MINUTE)
    }

    /// Does one more get an entry of its own?
    fn admit(&mut self, now: Instant) -> bool {
        if self.over(now) {
            (self.since, self.noted) = (Some(now), 0);
        }
        self.noted += 1;
        let own = self.noted <= FAILED_PER_MINUTE;
        self.left_out += u64::from(!own);
        own
    }

    /// How many got none, once their minute is over.
    fn take_left_out(&mut self, now: Instant) -> u64 {
        match self.over(now) {
            true => std::mem::take(&mut self.left_out),
            false => 0,
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Audit {
    pub fn lost(&self) -> Option<i64> {
        *lock(&self.lost)
    }
}

impl App {
    /// Write what happened into the audit log; it happened also when that fails.
    pub fn note_now(&self, entry: &AuditEntry) {
        if let Err(e) = self.store.audit(std::slice::from_ref(entry)) {
            self.not_noted(entry, &e);
        }
    }

    /// [`App::note_now`] beside the async tasks. Returns when it is written.
    pub async fn note(&self, entry: AuditEntry) {
        let app = self.clone();
        let _ = tokio::task::spawn_blocking(move || app.note_now(&entry)).await;
    }

    pub(crate) fn not_noted(&self, entry: &AuditEntry, error: &StoreError) {
        self.metrics.count(metrics::AUDIT_FAILURES, &[]);
        *lock(&self.audit.lost) = Some(now_ms());
        tracing::error!(%error, entry = %json!(entry), "NOT IN THE AUDIT LOG: an entry could not be written");
    }

    /// A wrong password for the account `user`, or for a name nobody has.
    pub(crate) async fn note_failed_sign_in(&self, user: Option<&str>) {
        // Before the store is asked: whether the name exists must not show in the time it takes.
        if lock(&self.audit.failed_sign_ins).admit(Instant::now()) {
            let entry = AuditEntry::now(Event::SignInFailed, None);
            self.note(if let Some(id) = user { entry.user(id) } else { entry }).await;
        }
    }

    /// Every minute: failed sign-ins without an entry of their own. Every hour: what is too old goes.
    fn keep_house(&self, expire: bool) {
        let left_out = lock(&self.audit.failed_sign_ins).take_left_out(Instant::now());
        if left_out > 0 {
            self.note_now(&AuditEntry::now(Event::SignInFailed, None).with("count", left_out));
        }
        if expire {
            let before = now_ms() - i64::from(self.config.audit_keep_days) * DAY_MS;
            loop {
                match self.store.expire_audit(before) {
                    Ok(true) => std::thread::sleep(Duration::from_millis(50)),
                    Ok(false) => break,
                    Err(e) => {
                        tracing::error!(error = %e, "deleting old entries of the audit log failed; the next try is in an hour");
                        break;
                    }
                }
            }
        }
    }
}

/// Look after the audit log until the task is aborted.
pub fn start(app: &App) -> tokio::task::JoinHandle<()> {
    let app = app.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(MINUTE);
        let mut minute = 0u32;
        loop {
            tick.tick().await;
            let app = app.clone();
            let _ = tokio::task::spawn_blocking(move || app.keep_house(minute == 0)).await;
            minute = (minute + 1) % 60;
        }
    })
}

// ───────────────────────── reading it ─────────────────────────

/// The filters of `GET /api/audit` and `/api/audit/export`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditQuery {
    /// Names of events, separated by commas.
    event: Option<String>,
    /// Id of who did it or whom it was done to.
    user: Option<String>,
    model: Option<String>,
    from: Option<i64>,
    to: Option<i64>,
    before: Option<u64>,
    limit: Option<usize>,
}

impl AuditQuery {
    fn filter(self) -> ApiResult<AuditFilter> {
        let named = |name: &str| Event::parse(name).ok_or_else(|| ApiError::bad_request("event: a name in it is no event"));
        let events = self.event.iter().flat_map(|e| e.split(',')).filter(|e| !e.is_empty()).map(named).collect::<ApiResult<_>>()?;
        Ok(AuditFilter { events, user: self.user, model: self.model, from: self.from, to: self.to, before: self.before })
    }
}

type Asked = Result<Query<AuditQuery>, QueryRejection>;

fn asked(caller: &Caller, query: Asked) -> ApiResult<AuditQuery> {
    if !caller.0.admin {
        return Err(ApiError::forbidden("Only an administrator can read the audit log"));
    }
    Ok(query.map_err(|_| ApiError::bad_request("a parameter is unknown or malformed; there are event, user, model, from, to, before, limit"))?.0)
}

pub(crate) async fn blocking<T: Send + 'static>(job: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(job).await.map_err(|e| StoreError::Backend(e.to_string()))?
}

/// A name, and n of "Former user #n".
type Person = (String, Option<u64>);

/// The names of users and models, looked up when somebody reads the log: they are not in it.
struct Names<F: Fn(&str) -> Option<Person>> {
    user: F,
    models: std::collections::HashMap<String, String>,
}

fn names(app: &App) -> ApiResult<Names<impl Fn(&str) -> Option<Person>>> {
    Ok(Names { user: author_names(app)?, models: app.store.models()?.into_iter().map(|m| (m.id, m.name)).collect() })
}

/// `GET /api/audit?event=&user=&model=&from=&to=&before=&limit=` (admin) → `{entries, next}`, the newest
/// first; `next` is the `before` of the next page.
pub async fn list(State(app): State<App>, caller: Caller, query: Asked) -> ApiResult<Json<Value>> {
    let query = asked(&caller, query)?;
    let limit = query.limit.unwrap_or(PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(ApiError::bad_request(format!("limit is 1 to {MAX_PAGE}")));
    }
    let filter = query.filter()?;
    blocking(move || {
        let mut found = app.store.audit_log(&filter, limit + 1)?;
        let more = found.len() > limit;
        found.truncate(limit);
        let next = found.last().filter(|_| more).map(|r| r.seq);
        let names = names(&app)?;
        let person = |id: &Option<String>| {
            id.as_ref().map(|id| {
                let (name, former) = (names.user)(id).unzip();
                json!({ "id": id, "name": name, "former": former.flatten() })
            })
        };
        let model = |id: &Option<String>| id.as_ref().map(|id| json!({ "id": id, "name": names.models.get(id) }));
        let view = |r: AuditRecord| {
            let e = r.entry;
            json!({ "seq": r.seq, "time": e.time, "event": e.event, "actor": person(&e.actor), "user": person(&e.user), "model": model(&e.model), "detail": e.detail })
        };
        let entries: Vec<Value> = found.into_iter().map(view).collect();
        Ok(Json(json!({ "entries": entries, "next": next, "keepDays": app.config.audit_keep_days })))
    })
    .await
}

/// The newest [`MAX_EXPORT`] entries, and whether there are older ones.
pub(crate) fn newest(app: &App, mut filter: AuditFilter) -> ApiResult<(Vec<AuditRecord>, bool)> {
    let mut found: Vec<AuditRecord> = Vec::new();
    while found.len() <= MAX_EXPORT {
        let part = app.store.audit_log(&filter, CHUNK)?;
        let last = part.len() < CHUNK;
        filter.before = part.last().map(|r| r.seq);
        found.extend(part);
        if last {
            break;
        }
    }
    let more = found.len() > MAX_EXPORT;
    found.truncate(MAX_EXPORT);
    Ok((found, more))
}

/// `GET /api/audit/export` (admin) with the filters of [`list`]: a CSV file, the newest first. At most
/// [`MAX_EXPORT`] entries: `X-Beam-More: true` says that there are older ones.
pub async fn export(State(app): State<App>, caller: Caller, query: Asked) -> ApiResult<Response> {
    let filter = asked(&caller, query)?.filter()?;
    let exporter = app.clone();
    let (csv, count, more) = blocking(move || {
        let app = exporter;
        let (found, more) = newest(&app, filter)?;
        let names = names(&app)?;
        let user = |id: &Option<String>| id.as_deref().and_then(|id| (names.user)(id)).map(|(name, _)| name).unwrap_or_default();
        let model = |id: &Option<String>| id.as_ref().and_then(|id| names.models.get(id)).cloned().unwrap_or_default();
        let keys: BTreeSet<&String> = found.iter().flat_map(|r| r.entry.detail.keys()).collect();
        // With a byte order mark, or Excel takes it for another encoding.
        let mut csv = String::from("\u{feff}seq,time,event,actor,actor name,user,user name,model,model name");
        keys.iter().for_each(|k| csv.push_str(&format!(",{}", cell(k))));
        for AuditRecord { seq, entry: e } in &found {
            let id = |id: &Option<String>| id.clone().unwrap_or_default();
            csv.push_str(&format!("\r\n{seq},{},{}", iso(e.time), e.event.name()));
            for value in [id(&e.actor), user(&e.actor), id(&e.user), user(&e.user), id(&e.model), model(&e.model)] {
                csv.push(',');
                csv.push_str(&cell(&value));
            }
            for key in &keys {
                csv.push(',');
                csv.push_str(&cell(e.detail.get(*key).map_or("", String::as_str)));
            }
        }
        csv.push_str("\r\n");
        Ok((csv, found.len(), more))
    })
    .await?;
    app.note(AuditEntry::now(Event::AuditExported, Some(&caller.0.id)).with("entries", count)).await;
    let mut response = ([(CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8")), (CONTENT_DISPOSITION, attachment("Beam audit log", "csv"))], csv)
        .into_response();
    if more {
        response.headers_mut().insert(HeaderName::from_static("x-beam-more"), HeaderValue::from_static("true"));
    }
    Ok(response)
}

/// A CSV cell. Names are chosen by users: one a spreadsheet would run as a formula gets a space in front, as
/// in the CSV export of a model.
fn cell(text: &str) -> String {
    let guard = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) { " " } else { "" };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

/// `2026-12-25T10:15:00.123Z`
pub(crate) fn iso(ms: i64) -> String {
    let (y, m, d) = crate::civil(ms.div_euclid(DAY_MS));
    let t = ms.rem_euclid(DAY_MS);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_of_failed_sign_ins_is_counted_not_listed() {
        let (mut gate, start) = (Gate::default(), Instant::now());
        let own = (0..1000).filter(|_| gate.admit(start)).count();
        assert_eq!(own, FAILED_PER_MINUTE as usize);
        assert_eq!(gate.take_left_out(start + Duration::from_secs(59)), 0, "it may go on");
        assert_eq!(gate.take_left_out(start + MINUTE), 980);
        assert_eq!(gate.take_left_out(start + MINUTE), 0);
        assert!(gate.admit(start + MINUTE));
    }

    #[test]
    fn cells_are_text_and_times_are_utc() {
        assert_eq!(cell("=1+\"2\""), "\" =1+\"\"2\"\"\"");
        assert_eq!(iso(1_766_657_700_123), "2025-12-25T10:15:00.123Z");
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
    }
}
