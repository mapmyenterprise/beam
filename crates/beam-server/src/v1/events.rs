//! `GET /models/{model}/events`: the changes of a model as server-sent events, from a [`Position`] on.
//!
//! - **The store is the queue.** A stream only knows how far it is. The hub says when something was stored; what
//!   comes right after the last event is taken from there, everything else is read from the store. So there is no
//!   gap and nothing twice, whether a change came before, during or after the connection was made.
//! - **The client sets the pace**: the next event is made when the one before was taken. A slow reader costs one
//!   page and catches up later, a stuck one waits without anything piling up.
//! - **It ends** before the next event when the token, the account or the role is gone: [`App::rights_changed`]
//!   wakes every stream, and each looks into the store, as a request does. It also looks every [`BEAT`].
//! - A stream does not keep its model loaded.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use tokio::sync::watch;

use super::*;
use crate::hub::{News, Stored};
use crate::metrics::Connected;
use crate::ws::Open;

/// A quiet stream sends a comment this often: proxies end connections on which nothing comes, often after a minute.
const BEAT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EventsQuery {
    since: Option<Position>,
}

impl Parameters for EventsQuery {
    const NAMES: &'static [&'static str] = &["since"];
}

struct Stream {
    app: App,
    model: String,
    user: String,
    /// The hash of the token, and when it expires.
    token: String,
    expires: i64,
    rights: watch::Receiver<()>,
    /// When the token and the role were last looked up.
    checked: Option<Instant>,
    news: watch::Receiver<News>,
    /// The version the events have come to, and the one there is.
    at: u64,
    version: u64,
    waiting: VecDeque<Bytes>,
    _open: Open,
    _counted: Connected,
}

/// `Last-Event-ID` is where a client that connects again was; it counts more than `since`, which is still in its
/// URL. With neither the stream begins now.
pub(super) async fn events(
    State(app): State<App>,
    TokenReader(user, token): TokenReader,
    id: Ids<String>,
    Params(q): Params<EventsQuery>,
    headers: HeaderMap,
) -> Res<Response> {
    let model = ids(id)?;
    role_on(&app, &user, &model)?;
    let from = match headers.get("last-event-id") {
        Some(last) => {
            let last = last.to_str().ok().and_then(|l| Position::try_from(l.to_string()).ok());
            Some(last.ok_or_else(|| problem("invalid-parameter", "Last-Event-ID is the id of the last event, or a version"))?)
        }
        None => q.since,
    };
    let open = Open::new(&app, &user.id).ok_or_else(|| {
        let detail = format!("One user may have {} streams and browser tabs open at the same time", app.config.max_connections_per_user);
        Problem { retry_after: Some(30), ..problem("too-many-connections", detail) }
    })?;
    // Listen first, then look: nothing falls in between.
    let news = app.hub.news(&model)?;
    let version = app.hub.version(&model).await?;
    let from = from.unwrap_or(Position { version, mark: None });
    let (here, name) = (app.clone(), model.clone());
    let from = work(&app, move || from.find(&here, &name, version)).await?;
    let stream = Stream {
        user: user.id,
        token: token.token_hash,
        expires: token.expires,
        rights: app.rights.subscribe(),
        checked: None,
        news,
        at: from.version,
        version,
        // Only an id: a client that comes back before the first change says from where.
        waiting: VecDeque::from([format!("id: {from}\n\n").into()]),
        _open: open,
        _counted: app.metrics.streaming(),
        app,
        model,
    };
    let body = futures_util::stream::unfold(stream, |mut s| async move {
        let next = s.next().await?;
        Some((Ok::<_, Infallible>(next), s))
    });
    // nginx would collect the events otherwise; Caddy sees it by the type.
    let headers = [(CONTENT_TYPE, "text/event-stream"), (HeaderName::from_static("x-accel-buffering"), "no")];
    Ok((headers, Body::from_stream(body)).into_response())
}

impl Stream {
    /// What is sent next, when there is something. `None`: the stream ends.
    async fn next(&mut self) -> Option<Bytes> {
        loop {
            // Closed: the server is stopping.
            if self.news.has_changed().is_err() || !self.may_go_on() {
                return None;
            }
            if let Some(event) = self.waiting.pop_front() {
                return Some(event);
            }
            let news = self.news.borrow_and_update().clone();
            if let Some(stored) = &news {
                self.version = self.version.max(stored.transaction.seq);
            }
            match news.filter(|s| s.transaction.seq == self.at + 1) {
                Some(stored) => {
                    self.waiting.push_back(text(&self.app, &stored).await.ok()?);
                    self.at += 1;
                }
                None if self.version > self.at => self.read().await?,
                None => {
                    let left = u64::try_from(self.expires - now_ms()).unwrap_or(0);
                    tokio::select! {
                        _ = self.news.changed() => {}
                        _ = self.rights.changed() => self.checked = None,
                        _ = tokio::time::sleep(Duration::from_millis(left)), if left < BEAT.as_millis() as u64 => {}
                        _ = tokio::time::sleep(BEAT) => self.waiting.push_back(Bytes::from_static(b":\n\n")),
                    }
                }
            }
        }
    }

    /// Do the token and the role still allow it?
    fn may_go_on(&mut self) -> bool {
        if now_ms() >= self.expires {
            return false;
        }
        if self.rights.has_changed().unwrap_or(true) {
            self.rights.mark_unchanged();
            self.checked = None;
        }
        if self.checked.is_some_and(|t| t.elapsed() < BEAT) {
            return true;
        }
        self.checked = Some(Instant::now());
        check_token(&self.app, &self.token, Scope::Read).is_ok_and(|(user, _)| user.id == self.user && role_on(&self.app, &user, &self.model).is_ok())
    }

    /// The next events from the store. `None` if that does not work; the client comes back.
    async fn read(&mut self) -> Option<()> {
        let (app, model, at) = (self.app.clone(), self.model.clone(), self.at);
        let page = work(&self.app, move || {
            let name = author_names(&app)?;
            let (mut page, mut size) = (Vec::new(), 0);
            for t in app.store.transactions_page(&model, at, PAGE)? {
                let text = event(&t, &name);
                size += text.len();
                if size > PAGE_BYTES && !page.is_empty() {
                    break;
                }
                page.push((t.seq, text));
            }
            Ok(page)
        });
        let page = page.await.ok()?;
        self.at = page.last()?.0;
        self.waiting.extend(page.into_iter().map(|(_, text)| text));
        Some(())
    }
}

/// The text of what was just stored. The names come from the store, so one stream writes it as [`work`], and the
/// others wait for that.
async fn text(app: &App, stored: &Arc<Stored>) -> Res<Bytes> {
    let write = || {
        let (app, stored) = (app.clone(), stored.clone());
        async move { work(&app.clone(), move || Ok(event(&stored.transaction, author_names(&app)?))).await }
    };
    stored.text.get_or_try_init(write).await.cloned()
}

/// JSON has no line breaks of its own, and an id only digits, `-` and letters.
fn event(t: &LoggedTransaction, name: impl Fn(&str) -> Option<(String, Option<u64>)>) -> Bytes {
    format!("id: {}\nevent: transaction\ndata: {}\n\n", Position::after(t), transaction(t, name)).into()
}
