//! The built web app (`web/dist`) as static files. Paths without a file extension that match no
//! file get `index.html` (client-side routes such as `/m/<id>`); missing assets stay `404`.

use std::path::{Path, PathBuf};

use axum::handler::HandlerWithoutStateExt;
use axum::http::{StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use axum::Router;
use tower_http::services::ServeDir;

pub fn router<S: Clone + Send + Sync + 'static>(dir: &Path) -> Router<S> {
    let index: PathBuf = dir.join("index.html");
    let spa = move |uri: Uri| {
        let index = index.clone();
        async move { spa(&index, &uri).await }
    };
    Router::new().fallback_service(ServeDir::new(dir).append_index_html_on_directories(true).fallback(spa.into_service()))
}

async fn spa(index: &Path, uri: &Uri) -> Response {
    let last = uri.path().rsplit('/').next().unwrap_or("");
    if last.contains('.') || uri.path().starts_with("/api/") {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    match tokio::fs::read_to_string(index).await {
        Ok(html) => Html(html).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "the web app is not installed").into_response(),
    }
}
