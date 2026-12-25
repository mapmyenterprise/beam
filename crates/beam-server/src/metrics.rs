//! Metrics for Prometheus (story 74; for operators: `docs/operations/server.md`, "Watching the server").
//!
//! - Served on an address of their own (`metrics_listen`), which is off by default: never on the port of the
//!   web app, so they cannot end up on the internet by a proxy that passes everything on.
//! - Labels only have values from lists of ours (routes as the router has them, codes of refusals): no names, no
//!   ids, nothing a client sends. So the number of time series stays bounded, too.
//! - Counting is a short lock and an addition. A scrape works on a copy, one at a time.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{MatchedPath, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::{App, StoreKind};

pub const TRANSACTIONS: &str = "beam_transactions_total";
pub const REFUSALS: &str = "beam_refusals_total";
pub const STORE_FAILURES: &str = "beam_store_failures_total";
pub const REQUESTS: &str = "beam_http_requests_total";
pub const SIGN_INS: &str = "beam_sign_ins_total";
pub const AUDIT_FAILURES: &str = "beam_audit_failures_total";

/// Every counter and what it says.
const COUNTERS: &[(&str, &str)] = &[
    (TRANSACTIONS, "Changes of models that were stored."),
    (REFUSALS, "Changes of models that were refused, by the code of the reason."),
    (STORE_FAILURES, "Changes that could not be stored; the model closed and was loaded again."),
    (REQUESTS, "HTTP requests by route, method and status; the route other is the web app and unknown addresses."),
    (SIGN_INS, "Sign-ins: ok, failed, or limited (refused because too many had failed)."),
    (AUDIT_FAILURES, "Entries of the audit log that could not be written; they are in the server's log."),
];

/// Upper bounds in seconds of the histogram of the time to store a change.
const BOUNDS: [f64; 10] = [0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 1.0, 5.0];

/// How long a scrape may ask the file system.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default)]
struct Data {
    /// By name and labels as they are written.
    counters: BTreeMap<(&'static str, String), u64>,
    /// Changes stored within each of [`BOUNDS`] and not within the one before; the last are the slower ones.
    stored: [u64; BOUNDS.len() + 1],
    stored_seconds: f64,
    connections: i64,
    streams: i64,
}

#[derive(Debug)]
pub struct Metrics(Mutex<Data>);

impl Default for Metrics {
    fn default() -> Metrics {
        let mut data = Data::default();
        // There from the start: an alert on an increase needs a value to increase from.
        for name in [TRANSACTIONS, STORE_FAILURES, AUDIT_FAILURES] {
            data.counters.insert((name, String::new()), 0);
        }
        for result in ["ok", "failed", "limited"] {
            data.counters.insert((SIGN_INS, labels(&[("result", result)])), 0);
        }
        Metrics(Mutex::new(data))
    }
}

/// `{a="b",c="d"}`; the values are ours and need no escaping.
fn labels(pairs: &[(&str, &str)]) -> String {
    let inner: Vec<String> = pairs.iter().map(|(k, v)| format!("{k}=\"{v}\"")).collect();
    match inner.is_empty() {
        true => String::new(),
        false => format!("{{{}}}", inner.join(",")),
    }
}

/// An open connection to a model or an event stream; it counts until this is dropped.
pub struct Connected(Arc<Metrics>, fn(&mut Data) -> &mut i64);

impl Drop for Connected {
    fn drop(&mut self) {
        *self.1(&mut self.0.data()) -= 1;
    }
}

impl Metrics {
    fn data(&self) -> std::sync::MutexGuard<'_, Data> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Count one. The values of the labels must come from a list of ours.
    pub fn count(&self, name: &'static str, pairs: &[(&str, &str)]) {
        *self.data().counters.entry((name, labels(pairs))).or_default() += 1;
    }

    /// A change was stored, which took `time`.
    pub fn stored(&self, time: Duration) {
        let seconds = time.as_secs_f64();
        let mut data = self.data();
        data.stored[BOUNDS.partition_point(|b| *b < seconds)] += 1;
        data.stored_seconds += seconds;
        *data.counters.entry((TRANSACTIONS, String::new())).or_default() += 1;
    }

    pub fn connected(self: &Arc<Metrics>) -> Connected {
        self.open(|d| &mut d.connections)
    }

    /// An event stream of `/api/v1`.
    pub fn streaming(self: &Arc<Metrics>) -> Connected {
        self.open(|d| &mut d.streams)
    }

    fn open(self: &Arc<Metrics>, gauge: fn(&mut Data) -> &mut i64) -> Connected {
        *gauge(&mut self.data()) += 1;
        Connected(self.clone(), gauge)
    }

    fn write(&self, out: &mut String) {
        let data = self.data().clone();
        for (name, help) in COUNTERS {
            head(out, name, "counter", help);
            for ((_, labels), value) in data.counters.iter().filter(|((n, _), _)| n == name) {
                let _ = writeln!(out, "{name}{labels} {value}");
            }
        }
        let name = "beam_store_seconds";
        head(out, name, "histogram", "Time to store a change, before anyone gets to see it.");
        let mut sum = 0;
        for (bound, n) in BOUNDS.iter().zip(data.stored) {
            sum += n;
            let _ = writeln!(out, "{name}_bucket{{le=\"{bound}\"}} {sum}");
        }
        sum += data.stored[BOUNDS.len()];
        let _ = writeln!(out, "{name}_bucket{{le=\"+Inf\"}} {sum}\n{name}_sum {}\n{name}_count {sum}", data.stored_seconds);
        gauge(out, "beam_connections", "Open connections to models, one per browser tab.", data.connections as f64);
        gauge(out, "beam_event_streams", "Open event streams of programs.", data.streams as f64);
    }
}

fn head(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
}

fn gauge(out: &mut String, name: &str, help: &str, value: f64) {
    head(out, name, "gauge", help);
    let _ = writeln!(out, "{name} {value}");
}

/// Everything, in Prometheus' text format. Asks the file system.
fn text(app: &App) -> String {
    let flag = |b: bool| f64::from(u8::from(b));
    let mut out = String::new();
    head(&mut out, "beam_info", "gauge", "The version of the server.");
    let _ = writeln!(out, "beam_info{{version=\"{}\"}} 1", env!("CARGO_PKG_VERSION"));
    app.metrics.write(&mut out);
    gauge(&mut out, "beam_models_loaded", "Models in memory.", app.hub.loaded().len() as f64);

    let backups = app.config.backup_dir.is_some();
    gauge(&mut out, "beam_backup_configured", "1 if this server makes backups.", flag(backups));
    if backups {
        let b = app.backups.get();
        let time = b.last_good.unwrap_or(0) as f64;
        gauge(&mut out, "beam_backup_last_success_timestamp_seconds", "When the last good backup was made; 0 if there is none.", time);
        gauge(&mut out, "beam_backup_last_attempt_success", "0 if the last attempt failed and no backup was made since.", flag(b.failure.is_none()));
        gauge(&mut out, "beam_backup_unreadable_models", "Models that could not be read for the last backup.", b.unreadable.len() as f64);
    }
    if app.config.store == StoreKind::Sqlite {
        let size = |name: &str| std::fs::metadata(app.config.data_dir.join(name)).map_or(0, |m| m.len());
        gauge(&mut out, "beam_database_bytes", "Size of the database with its write-ahead log.", (size("beam.db") + size("beam.db-wal")) as f64);
    }
    #[cfg(feature = "sqlite-system")]
    if app.config.store != StoreKind::Memory {
        if let Ok(free) = fs4::available_space(&app.config.data_dir) {
            gauge(&mut out, "beam_data_free_bytes", "Free space where the data folder is.", free as f64);
        }
    }
    out
}

/// Counts every request of the server's own port. The route is the pattern (`/api/models/{id}`), never the address.
pub async fn count_request(State(app): State<App>, request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().cloned();
    let method = match *request.method() {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::HEAD => "HEAD",
        _ => "other",
    };
    let response = next.run(request).await;
    let route = route.as_ref().map_or("other", MatchedPath::as_str);
    app.metrics.count(REQUESTS, &[("route", route), ("method", method), ("status", response.status().as_str())]);
    response
}

/// `GET /metrics`. One at a time: scrapes that come faster than the disk answers do not pile up.
async fn scrape(State((app, one)): State<(App, Arc<Semaphore>)>) -> Response {
    let busy = || (StatusCode::SERVICE_UNAVAILABLE, "busy with another scrape").into_response();
    let Ok(permit) = one.try_acquire_owned() else { return busy() };
    let work = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        text(&app)
    });
    match tokio::time::timeout(PATIENCE, work).await {
        Ok(Ok(text)) => ([(CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")], text).into_response(),
        _ => busy(),
    }
}

/// Serve `/metrics` on `metrics_listen`, if there is one, until the task is aborted.
pub async fn listen(app: &App) -> Result<Option<(SocketAddr, tokio::task::JoinHandle<()>)>, String> {
    let Some(address) = &app.config.metrics_listen else { return Ok(None) };
    let failed = |e: std::io::Error| format!("metrics_listen {address}: {e}");
    let listener = TcpListener::bind(address).await.map_err(failed)?;
    let addr = listener.local_addr().map_err(failed)?;
    let router = Router::new().route("/metrics", get(scrape)).with_state((app.clone(), Arc::new(Semaphore::new(1))));
    tracing::info!(listen = %addr, "metrics");
    let task = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, router).await {
            tracing::error!(error = %e, "the metrics stopped");
        }
    });
    Ok(Some((addr, task)))
}
