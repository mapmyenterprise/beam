//! What the server has about one user, as a JSON file (story 76): for the user in the account menu, for an
//! administrator when somebody asks. What is kept where, and for how long: `docs/operations/privacy.md`.
//!
//! - **No secrets:** neither the password's hash nor those of tokens and links. Whoever gets the file could try
//!   to guess a password with them.
//! - **Changes to models are listed, not repeated:** model, version, time, kind and label. What was changed belongs
//!   to the model, which others wrote too; whoever may open it can download it.
//! - **A model the user can no longer open is only an id:** its name and the labels of changes can say what is
//!   in it. That also holds when an administrator makes the file, because the user gets it.
//! - **Nobody else is in it:** an entry of the audit log says that somebody else did it, not who.

use std::collections::{BTreeMap, HashMap};

use archimate_core::edit::TxKind;
use archimate_core::sync::Role;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::api::{account, attachment, models_of, now_ms, ApiError, ApiResult, Caller};
use crate::audit::{blocking, iso, newest};
use crate::store::{AuditEntry, AuditFilter, Event, Scope, StoreError, User};
use crate::App;

/// Goes up when something in the file gets another meaning.
const FORMAT: u32 = 1;

/// The file. Times are UTC, as `2026-12-25T10:15:00.123Z`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserData {
    beam_format: u32,
    kind: &'static str,
    exported: String,
    account: Account,
    /// Models with a role of their own; an administrator can open the others, too.
    roles: Vec<RoleOn>,
    /// Models they put on the server.
    models_created: Vec<Created>,
    invite_links: Vec<InviteLink>,
    access_tokens: Vec<Token>,
    changes: Vec<Changes>,
    /// What they did and what was done to their account, the newest first.
    audit_log: Vec<Entry>,
    /// The audit log has more, older entries about them.
    audit_log_cut_off: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    id: String,
    username: String,
    name: String,
    administrator: bool,
    disabled: bool,
    created: String,
    last_sign_in: Option<String>,
}

#[derive(Serialize)]
struct Model {
    id: String,
    /// None: they cannot open it any more.
    name: Option<String>,
}

#[derive(Serialize)]
struct RoleOn {
    model: Model,
    role: Role,
}

#[derive(Serialize)]
struct Created {
    model: Model,
    created: String,
}

#[derive(Serialize)]
struct InviteLink {
    id: String,
    model: Model,
    role: Role,
    created: String,
    expires: String,
    once: bool,
    uses: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    id: String,
    name: String,
    scopes: Vec<Scope>,
    created: String,
    expires: String,
    last_used: Option<String>,
}

#[derive(Serialize)]
struct Changes {
    model: Model,
    changes: Vec<Change>,
}

#[derive(Serialize)]
struct Change {
    version: u64,
    time: String,
    kind: TxKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    time: String,
    event: Event,
    /// They did it, not somebody else or the server.
    by_user: bool,
    /// It was done to their account.
    about_user: bool,
    /// Its id.
    model: Option<String>,
    detail: BTreeMap<String, String>,
}

fn collect(app: &App, user: &User) -> ApiResult<UserData> {
    let store = &app.store;
    let open: HashMap<String, String> = models_of(app, user)?.into_iter().map(|(m, _)| (m.id, m.name)).collect();
    let model = |id: &str| Model { id: id.into(), name: open.get(id).cloned() };
    let (mut models_created, mut invite_links, mut changes) = (Vec::new(), Vec::new(), Vec::new());
    for m in store.models()? {
        if m.created_by == user.id {
            models_created.push(Created { model: model(&m.id), created: iso(m.created) });
        }
        for i in store.invites(&m.id)?.into_iter().filter(|i| i.created_by == user.id) {
            let (created, expires) = (iso(i.created), iso(i.expires));
            invite_links.push(InviteLink { id: i.id, model: model(&m.id), role: i.role, created, expires, once: i.once, uses: i.uses });
        }
        let own = store.contributions(&m.id, &user.id)?;
        if !own.is_empty() {
            let labels = open.contains_key(&m.id);
            let change = |c: crate::store::Contribution| Change { version: c.version, time: iso(c.time), kind: c.kind, label: labels.then_some(c.label) };
            changes.push(Changes { model: model(&m.id), changes: own.into_iter().map(change).collect() });
        }
    }
    let (entries, audit_log_cut_off) = newest(app, AuditFilter { user: Some(user.id.clone()), ..AuditFilter::default() })?;
    let is_user = |id: &Option<String>| id.as_ref() == Some(&user.id);
    let entry =
        |e: AuditEntry| Entry { time: iso(e.time), event: e.event, by_user: is_user(&e.actor), about_user: is_user(&e.user), model: e.model, detail: e.detail };
    let token = |t: crate::store::AccessToken| Token {
        id: t.id,
        name: t.name,
        scopes: t.scopes,
        created: iso(t.created),
        expires: iso(t.expires),
        last_used: t.last_used.map(iso),
    };
    Ok(UserData {
        beam_format: FORMAT,
        kind: "beam-user-data",
        exported: iso(now_ms()),
        account: Account {
            id: user.id.clone(),
            username: user.username.clone(),
            name: user.name.clone(),
            administrator: user.admin,
            disabled: user.disabled,
            created: iso(user.created),
            last_sign_in: user.last_sign_in.map(iso),
        },
        roles: store.grants_of(&user.id)?.into_iter().map(|(id, role)| RoleOn { model: model(&id), role }).collect(),
        models_created,
        invite_links,
        access_tokens: store.tokens(&user.id)?.into_iter().map(token).collect(),
        changes,
        audit_log: entries.into_iter().map(|r| entry(r.entry)).collect(),
        audit_log_cut_off,
    })
}

/// The file about `user`, with an entry in the audit log about who took it.
async fn export(app: App, by: &User, user: User) -> ApiResult<Response> {
    // It goes through the whole history: only a few at once, like the exports of `/api/v1`.
    let turn = app.api.work.clone().acquire_owned().await.expect("never closed");
    let entry = AuditEntry::now(Event::UserDataExported, Some(&by.id)).user(&user.id);
    let name = attachment(&format!("beam-data-{}", user.username), "json");
    let collector = app.clone();
    let file = blocking(move || {
        let _turn = turn;
        serde_json::to_vec_pretty(&collect(&collector, &user)?).map_err(|e| StoreError::Backend(e.to_string()).into())
    })
    .await?;
    app.note(entry).await;
    Ok(([(CONTENT_TYPE, HeaderValue::from_static("application/json")), (CONTENT_DISPOSITION, name)], file).into_response())
}

/// `GET /api/me/export`: what the server has about the caller.
pub async fn export_own(State(app): State<App>, Caller(user): Caller) -> ApiResult<Response> {
    export(app, &user.clone(), user).await
}

/// `GET /api/users/{id}/export` (admin): the same about another user.
pub async fn export_user(State(app): State<App>, Caller(caller): Caller, Path(id): Path<String>) -> ApiResult<Response> {
    if !caller.admin {
        return Err(ApiError::forbidden("Only an administrator can export another user's data"));
    }
    let user = account(&app, &id)?;
    export(app, &caller, user).await
}
