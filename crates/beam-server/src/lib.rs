//! The Beam server (backlog 69, 70, 71, 73, 19.2, 19.4, 19.7; `docs/collaboration-concept.md`):
//! one process that serves the web app, keeps shared models and lets 2–5 people edit one model
//! at the same time over a WebSocket.
//!
//! - [`hub`]: one actor per open model around `archimate_core::sync::Authority`.
//! - [`ws`]: the sync protocol (`archimate_core::sync::{ClientMsg, ServerMsg}`) as JSON frames.
//! - [`api`]: REST for sign-in, accounts, models (upload, download, list) and sharing.
//! - [`v1`]: the public REST API `/api/v1` for other programs, with personal access tokens.
//!   [`v1::mcp`]: `/mcp`, the same for language models.
//! - [`store`]: users, grants, models, the transaction log and snapshots (memory, files, SQLite).
//! - `backup`: backups of the SQLite store, their check, restore (feature `sqlite`).
//! - [`audit`]: who did what to accounts, access and data; for administrators.
//! - [`metrics`]: for Prometheus, on an address of their own. [`status`]: how the backups are doing.
//! - [`auth`]: argon2id passwords, cookie sessions, login limits, the `Origin` check.
//!
//! Operations (configuration, Docker, upgrades): `docs/operations/server.md`.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use archimate_core::sync::Role;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use tokio::net::TcpListener;
use tower_http::set_header::SetResponseHeaderLayer;

pub mod api;
pub mod audit;
pub mod auth;
#[cfg(feature = "sqlite-system")]
pub mod backup;
pub mod config;
pub mod hub;
pub mod metrics;
pub mod privacy;
pub mod status;
pub mod store;
pub mod v1;
mod web;
pub mod ws;

pub use config::{Config, LogFormat, StoreKind};

use auth::{Authenticator, LoginLimiter, MinuteLimiter, Passwords, Sessions};
use hub::{Hub, HubSettings};
use store::{AuditEntry, Event, Store, StoreError, User, UserChange};

/// What every handler shares.
#[derive(Clone)]
pub struct App(Arc<AppInner>);

pub struct AppInner {
    pub config: Config,
    pub store: Arc<dyn Store>,
    pub hub: Hub,
    pub sessions: Arc<Sessions>,
    /// Who a request belongs to; the sessions today (OIDC later). Access tokens do not come through here.
    pub auth: Arc<dyn Authenticator>,
    pub passwords: Passwords,
    pub limiter: LoginLimiter,
    pub metrics: Arc<metrics::Metrics>,
    pub audit: audit::Audit,
    pub backups: Arc<status::BackupState>,
    pub started: status::Started,
    pub api: ApiLimits,
    pub connections: ws::Connections,
    /// Held while an account changes, so that two administrators cannot remove each other's rights
    /// at once and a password check still holds when the new password is stored.
    pub accounts: tokio::sync::Mutex<()>,
    /// Changes with every token, account or role that is taken away: open event streams look whether they may go on.
    pub(crate) rights: tokio::sync::watch::Sender<()>,
}

/// What `/api/v1` may use of the server.
pub struct ApiLimits {
    /// Requests by user id, and wrong tokens by address.
    pub requests: MinuteLimiter,
    /// Searches, exports and the like that run at the same time; the next ones wait.
    pub work: Arc<tokio::sync::Semaphore>,
    /// Writes happen one at a time, so that no two make each other start again.
    pub writing: tokio::sync::Mutex<()>,
    /// Commands per second by user id, as the connections count them.
    pub(crate) commands: std::sync::Mutex<std::collections::HashMap<String, ws::Bucket>>,
    /// Changes over MCP that wait for their commit.
    pub(crate) proposals: v1::mcp::Proposals,
}

impl std::ops::Deref for App {
    type Target = AppInner;
    fn deref(&self) -> &AppInner {
        &self.0
    }
}

impl App {
    pub fn new(config: Config, store: Arc<dyn Store>) -> Result<App, String> {
        let sessions = Arc::new(Sessions::new(&config));
        let metrics = Arc::new(metrics::Metrics::default());
        let hub = Hub::new(
            store.clone(),
            HubSettings {
                snapshot_every: config.snapshot_every,
                idle_unload: Duration::from_secs(config.idle_unload_seconds),
                outbound: 1024,
                max_message: config.max_message_bytes,
                max_model: config.max_model_bytes,
                metrics: metrics.clone(),
            },
        );
        Ok(App(Arc::new(AppInner {
            passwords: Passwords::new(&config)?,
            limiter: LoginLimiter::new(&config),
            connections: ws::Connections::default(),
            metrics,
            audit: audit::Audit::default(),
            backups: Arc::default(),
            started: status::Started::default(),
            api: ApiLimits {
                requests: MinuteLimiter::default(),
                work: Arc::new(tokio::sync::Semaphore::new(v1::WORKERS)),
                writing: tokio::sync::Mutex::default(),
                commands: std::sync::Mutex::default(),
                proposals: v1::mcp::Proposals::default(),
            },
            accounts: tokio::sync::Mutex::new(()),
            rights: tokio::sync::watch::Sender::new(()),
            auth: sessions.clone(),
            sessions,
            hub,
            store,
            config,
        })))
    }

    /// The signed-in user of a request.
    pub fn user(&self, headers: &HeaderMap) -> Option<User> {
        let id = self.auth.authenticate(headers)?;
        self.active_user(&id).ok().flatten()
    }

    /// The account `id`, unless it is disabled or deleted.
    pub fn active_user(&self, id: &str) -> Result<Option<User>, StoreError> {
        Ok(self.store.user_by_id(id)?.filter(|u| !u.disabled))
    }

    /// The role `user` has on `model` right now; `None` also for a disabled or deleted account.
    pub fn current_role(&self, user: &str, model: &str) -> Result<Option<Role>, StoreError> {
        match self.active_user(user)? {
            Some(user) => self.access(&user, model),
            None => Ok(None),
        }
    }

    /// After a token, an account or a role changed in the store.
    pub(crate) fn rights_changed(&self) {
        self.rights.send_replace(());
    }

    /// Open connections of `user` to `model` get the role they have now, or are closed.
    pub(crate) async fn follow_role(&self, user: &str, model: &str) {
        self.rights_changed();
        let role = self.current_role(user, model).unwrap_or_else(|e| {
            tracing::error!(error = %e, "cannot read a role; the connection is closed");
            None
        });
        self.hub.set_role(model, user, role).await;
    }

    /// [`App::follow_role`] on every open model (administrator rights changed).
    pub(crate) async fn follow_roles(&self, user: &str) {
        // Event streams do not need their model to be loaded.
        self.rights_changed();
        for model in self.hub.loaded() {
            self.follow_role(user, &model).await;
        }
    }

    /// The user's role on `model` (an administrator owns every model); `None` also when the
    /// model does not exist.
    pub fn access(&self, user: &User, model: &str) -> Result<Option<Role>, StoreError> {
        if self.store.model(model)?.is_none() {
            return Ok(None);
        }
        if user.admin {
            return Ok(Some(Role::Owner));
        }
        self.store.role(model, &user.id)
    }

    pub fn model_exists(&self, model: &str) -> bool {
        matches!(self.store.model(model), Ok(Some(_)))
    }

    pub(crate) fn hub_outbound(&self) -> usize {
        1024
    }

    /// Create the administrator of the configuration if the server has no active one. An
    /// administrator deleted or renamed later does not come back with the old password. If the
    /// account exists but is no administrator (a rescue by hand, `docs/operations/server.md`), it
    /// becomes one with the configured password.
    pub async fn ensure_admin(&self) -> Result<(), String> {
        if self.store.users().map_err(|e| e.to_string())?.iter().any(|u| u.admin && !u.disabled) {
            return Ok(());
        }
        let Some(username) = self.config.admin_user.clone() else {
            tracing::warn!("no administrator and no BEAM_ADMIN_USER: nobody can manage this server");
            return Ok(());
        };
        let username = username.trim().to_lowercase();
        let existing = self.store.user_by_name(&username).map_err(|e| e.to_string())?;
        let Some(password) = self.config.admin_password.clone() else {
            return Err(format!("there is no active administrator: to set up '{username}', give BEAM_ADMIN_PASSWORD_FILE (or BEAM_ADMIN_PASSWORD)"));
        };
        if let Some(user) = existing {
            let hash = api::hash_password(self, password).await.map_err(|e| format!("setting up the administrator: {e:?}"))?;
            let change = UserChange { admin: Some(true), disabled: Some(false), password_hash: Some(hash), ..UserChange::default() };
            self.store.delete_tokens(&user.id).map_err(|e| e.to_string())?;
            let entry = |event| AuditEntry::now(event, None).user(&user.id).with("by", "configuration");
            self.store.update_user(&user.id, &change, &[entry(Event::AdminGranted), entry(Event::PasswordReset)]).map_err(|e| e.to_string())?;
            tracing::warn!(user = %user.id, "no active administrator: this account is one again, with the configured password");
            return Ok(());
        }
        let user = api::new_user(self, &username, password, None, true, None).await.map_err(|e| format!("creating the administrator: {e:?}"))?;
        tracing::info!(user = %user.id, "administrator created");
        Ok(())
    }
}

/// Open the store the configuration names.
pub fn open_store(config: &Config) -> Result<Arc<dyn Store>, String> {
    Ok(match config.store {
        StoreKind::Memory => Arc::new(store::MemoryStore::new()),
        StoreKind::File => Arc::new(store::FileStore::open(&config.data_dir).map_err(|e| e.to_string())?),
        #[cfg(feature = "sqlite-system")]
        StoreKind::Sqlite => Arc::new(store::SqliteStore::open(&config.data_dir).map_err(|e| e.to_string())?),
        #[cfg(not(feature = "sqlite-system"))]
        StoreKind::Sqlite => return Err("this server was built without SQLite (cargo feature `sqlite`); use store = \"file\"".into()),
    })
}

/// Year, month and day of a day since 1970 (the Gregorian calendar, after Howard Hinnant's
/// `civil_from_days`).
pub(crate) fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, doy - (153 * mp + 2) / 5 + 1)
}

async fn healthz() -> &'static str {
    "ok"
}

/// Ready when the store can write.
async fn readyz(axum::extract::State(app): axum::extract::State<App>) -> impl IntoResponse {
    let store = app.store.clone();
    match tokio::task::spawn_blocking(move || store.ping()).await {
        Ok(Ok(())) => (StatusCode::OK, "ready"),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "storage not writable"),
    }
}

/// Every route of the server.
pub fn router(app: App) -> Router {
    let mut r = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .nest("/api/v1", v1::routes(&app))
        .nest("/api", api::routes(&app))
        .merge(v1::mcp::routes(&app));
    if let Some(dir) = &app.config.web_dir {
        r = r.merge(web::router(dir));
    }
    for (name, value) in HEADERS {
        r = r.layer(SetResponseHeaderLayer::if_not_present(name, HeaderValue::from_static(value)));
    }
    r.layer(axum::middleware::from_fn_with_state(app.clone(), metrics::count_request)).with_state(app)
}

/// Security headers of every answer that has none of its own ([`web`] has, for the app): what the API
/// sends is data, never a page, never framed, and nothing another site may embed.
const HEADERS: [(HeaderName, &str); 7] = [
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::X_FRAME_OPTIONS, "DENY"),
    (header::REFERRER_POLICY, "same-origin"),
    (header::CONTENT_SECURITY_POLICY, "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"),
    (HeaderName::from_static("cross-origin-opener-policy"), "same-origin"),
    (HeaderName::from_static("cross-origin-resource-policy"), "same-origin"),
    // Beam uses the clipboard and nothing else a page has to be allowed.
    (
        HeaderName::from_static("permissions-policy"),
        "camera=(), microphone=(), geolocation=(), display-capture=(), payment=(), usb=(), serial=(), hid=(), bluetooth=(), midi=(), publickey-credentials-get=()",
    ),
];

/// How long a stopping server waits for clients that do not take their answers.
const LAST_ANSWERS: Duration = Duration::from_secs(5);

/// Serve on `listener` until `shutdown` completes; then every model writes its snapshot and
/// every connection gets `refused: shutdown`. Answers that are still on their way have [`LAST_ANSWERS`].
pub async fn serve(app: App, listener: TcpListener, shutdown: impl Future<Output = ()> + Send + 'static) -> std::io::Result<()> {
    let hub = app.hub.clone();
    let service = router(app).into_make_service_with_connect_info::<SocketAddr>();
    let (closed, models_closed) = tokio::sync::oneshot::channel();
    let served = axum::serve(listener, service).with_graceful_shutdown(async move {
        shutdown.await;
        tracing::info!("shutting down");
        hub.shutdown().await;
        let _ = closed.send(());
    });
    let late = async {
        if models_closed.await.is_err() {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(LAST_ANSWERS).await;
    };
    tokio::select! {
        done = served => done,
        _ = late => {
            tracing::warn!("some clients did not take their answers; stopping anyway");
            Ok(())
        }
    }
}

/// A server running in the background (tests, embedding).
pub struct Running {
    pub addr: SocketAddr,
    /// Where the metrics are, if they are on.
    pub metrics: Option<SocketAddr>,
    pub app: App,
    background: Vec<tokio::task::JoinHandle<()>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

/// Start a server on `listen` (`127.0.0.1:0` for an ephemeral port).
pub async fn spawn(config: Config, store: Arc<dyn Store>) -> Result<Running, String> {
    let listener = TcpListener::bind(&config.listen).await.map_err(|e| format!("{}: {e}", config.listen))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let app = App::new(config, store)?;
    app.ensure_admin().await?;
    let (metrics, metrics_task) = metrics::listen(&app).await?.unzip();
    let background = metrics_task.into_iter().chain([audit::start(&app)]).collect();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(serve(app.clone(), listener, async move {
        let _ = stopped.await;
    }));
    Ok(Running { addr, metrics, app, background, stop: Some(stop), task })
}

impl Running {
    /// Shut down gracefully and wait until the server has stopped.
    pub async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = (&mut self.task).await;
        for task in self.background {
            task.abort();
            let _ = task.await;
        }
    }
}
