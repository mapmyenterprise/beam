//! The built web app (`web/dist`) as static files. Paths without a file extension that match no
//! file get `index.html` (client-side routes such as `/m/<id>`); missing assets stay `404`.
//! Every `index.html` it sends carries `<meta name="beam-server">`: only then does the app look for
//! a server at all (bug 140; the release ZIP on a plain web server makes no request).

use std::path::{Path, PathBuf};

use axum::extract::Request;
use axum::handler::HandlerWithoutStateExt;
use axum::http::header::{CONTENT_SECURITY_POLICY, X_FRAME_OPTIONS};
use axum::http::{HeaderValue, StatusCode, Uri};
use axum::middleware::{from_fn, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tower_http::services::ServeDir;

/// The frame jArchi scripts run in: it has no origin (`sandbox`), and only Beam's own page may frame it.
/// Its page forbids the network (`web/public/script-sandbox.html`).
const SANDBOX: &str = "/script-sandbox.html";
const SANDBOX_POLICY: &str = "sandbox allow-scripts; frame-ancestors 'self'";

async fn sandbox_headers(request: Request, next: Next) -> Response {
    let sandbox = request.uri().path() == SANDBOX;
    let mut response = next.run(request).await;
    if sandbox {
        let headers = response.headers_mut();
        headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(SANDBOX_POLICY));
        headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    }
    response
}

pub fn router<S: Clone + Send + Sync + 'static>(dir: &Path) -> Router<S> {
    let index: PathBuf = dir.join("index.html");
    let file = index.clone();
    let spa = move |uri: Uri| {
        let index = index.clone();
        async move { spa(&index, &uri).await }
    };
    // `ServeDir` must not send the file as it is on disk: `/` and `/index.html` get the marker too.
    Router::new()
        .route("/index.html", get(move || async move { page(&file, "/").await }))
        .fallback_service(ServeDir::new(dir).append_index_html_on_directories(false).fallback(spa.into_service()))
        .layer(from_fn(sandbox_headers))
}

async fn spa(index: &Path, uri: &Uri) -> Response {
    let last = uri.path().rsplit('/').next().unwrap_or("");
    if last.contains('.') || uri.path().starts_with("/api/") {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    page(index, uri.path()).await
}

async fn page(index: &Path, path: &str) -> Response {
    match tokio::fs::read_to_string(index).await {
        Ok(html) => Html(marked(&html, path)).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "the web app is not installed").into_response(),
    }
}

/// `index.html` with the server's marker and, below the root (`/m/<id>`), a `<base>` that leads back
/// to it: the asset URLs are relative, and a base set by a script comes too late for the browser's
/// preload scanner. Relative, so that it also holds behind a proxy that serves Beam from a folder.
fn marked(html: &str, path: &str) -> String {
    let depth = path.matches('/').count().saturating_sub(1);
    let base = if depth > 0 { format!(r#"<base href="{}">"#, "../".repeat(depth)) } else { String::new() };
    html.replacen("<head>", &format!(r#"<head><meta name="beam-server" content="1">{base}"#), 1)
}
