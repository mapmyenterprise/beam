//! Storage (backlog 70, 19.4; collaboration concept §5): users, grants, models, the transaction
//! log and snapshots, behind one trait so the server runs on any of them:
//!
//! - [`MemoryStore`]: nothing survives a restart; tests and trying the server out.
//! - [`FileStore`]: plain files; builds everywhere (no C compiler).
//! - `SqliteStore` (cargo feature `sqlite`): one SQLite database in WAL mode (decision D7).
//!
//! The rules every store keeps (checked by the same tests for each, `tests/store.rs`):
//! - `append` returns only once the transaction is durable: the server acknowledges a transaction
//!   after it is stored (COLLAB-4).
//! - A model is loaded from its latest snapshot plus the transactions after it.
//! - Snapshots are real `.archimate` files (with every image), so Archi can open any of them.
//! - What a change of accounts or access takes as `audit` goes into the audit log with it: both are stored or
//!   neither. The log is only ever added to, and what is too old goes ([`Store::expire_audit`]).
//!
//! The calls are blocking; the server runs them on tokio's blocking pool.

use std::collections::BTreeMap;

use archimate_core::edit::{LoggedTransaction, TxKind};
use archimate_core::sync::Role;
use serde::{Deserialize, Serialize};

mod audit;
mod file;
mod memory;
#[cfg(feature = "sqlite-system")]
mod sqlite;

pub use audit::{AuditEntry, AuditFilter, AuditRecord, Event};
pub use file::FileStore;
pub use memory::MemoryStore;
#[cfg(feature = "sqlite-system")]
pub use sqlite::{audit_in, copy_database, delete_again, is_in_use, SqliteStore, MIGRATIONS as SQLITE_MIGRATIONS};

/// A local account. `id` is what the log stores as author (pseudonymous, NFR PRIV-1); the name
/// lives only here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    /// Login name, lower case, unique.
    pub username: String,
    /// The name others see.
    pub name: String,
    pub admin: bool,
    /// Milliseconds since 1970.
    pub created: i64,
    /// argon2id PHC string; none for accounts that sign in elsewhere (OIDC later).
    #[serde(default)]
    pub password_hash: Option<String>,
    /// A disabled account cannot sign in; it keeps its roles and its name in the history.
    #[serde(default)]
    pub disabled: bool,
    /// Milliseconds since 1970; none before the first sign-in.
    #[serde(default)]
    pub last_sign_in: Option<i64>,
}

/// What to change about an account; `None` leaves the field as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserChange {
    pub name: Option<String>,
    pub admin: Option<bool>,
    pub disabled: Option<bool>,
    pub password_hash: Option<String>,
    pub last_sign_in: Option<i64>,
}

impl UserChange {
    pub(crate) fn apply(&self, user: &mut User) {
        if let Some(name) = &self.name {
            user.name = name.clone();
        }
        if let Some(admin) = self.admin {
            user.admin = admin;
        }
        if let Some(disabled) = self.disabled {
            user.disabled = disabled;
        }
        if let Some(hash) = &self.password_hash {
            user.password_hash = Some(hash.clone());
        }
        if let Some(time) = self.last_sign_in {
            user.last_sign_in = Some(time);
        }
    }
}

/// An invite link to one model (story 139). The link's token is random and kept only as a hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub model: String,
    pub role: Role,
    /// `auth::token_hash` of the token.
    pub token_hash: String,
    /// Milliseconds since 1970.
    pub created: i64,
    /// Id of the owner who made it.
    pub created_by: String,
    /// Milliseconds since 1970: no longer accepted from then on.
    pub expires: i64,
    /// Accepted by one user only; otherwise by anyone until it expires.
    pub once: bool,
    /// How many users got their role through it.
    pub uses: u64,
}

/// What a personal access token may do, at most what its user may. A token that writes also reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "model:read")]
    Read,
    /// `POST /api/v1/models/{id}/transactions`.
    #[serde(rename = "model:write")]
    Write,
}

/// What is kept with a transaction that came as a request to `/api/v1`, so that the same request again,
/// however much later, gets the same answer and changes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiRequest {
    /// Of what was asked for: the same `tx` with something else is a mistake.
    pub hash: String,
    /// The ids of what was created, by `ref`.
    pub created: BTreeMap<String, String>,
}

/// A transaction with its [`ApiRequest`], as the answer needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct AnsweredRequest {
    pub version: u64,
    pub author: String,
    pub label: String,
    pub request: ApiRequest,
}

/// A personal access token for `/api/v1` (story 65). The token itself is random and kept only as a hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessToken {
    pub id: String,
    /// Id of the user it stands for.
    pub user: String,
    /// What the user calls it.
    pub name: String,
    pub scopes: Vec<Scope>,
    /// `auth::token_hash` of the token.
    pub token_hash: String,
    /// Milliseconds since 1970.
    pub created: i64,
    /// Milliseconds since 1970: no longer accepted from then on.
    pub expires: i64,
    /// Milliseconds since 1970, to the hour; none before the first use.
    #[serde(default)]
    pub last_used: Option<i64>,
}

/// A shared model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Server-assigned id (`m-…`), the one in `/api/models/{id}`.
    pub id: String,
    pub name: String,
    /// Milliseconds since 1970.
    pub created: i64,
    /// Id of the user who uploaded it.
    pub created_by: String,
}

/// A stored model file at a version.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub version: u64,
    /// The `.archimate` file as `archive::save_with_all_images` writes it.
    pub file: Vec<u8>,
}

/// One change a user made to a model, without what it changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Contribution {
    pub version: u64,
    /// Milliseconds since 1970.
    pub time: i64,
    pub label: String,
    pub kind: TxKind,
}

/// How many snapshots a store keeps per model besides the first one (version 0, the upload).
pub const KEEP_SNAPSHOTS: usize = 3;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum StoreError {
    #[error("already exists: {0}")]
    Exists(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("storage error: {0}")]
    Backend(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub(crate) fn backend(e: impl std::fmt::Display) -> StoreError {
    StoreError::Backend(e.to_string())
}

/// Everything the server keeps. See the module documentation for the rules.
pub trait Store: Send + Sync {
    /// Can the store still write? (`/readyz`)
    fn ping(&self) -> Result<()>;

    /// Add a user; `Exists` if the username is taken.
    fn create_user(&self, user: &User, audit: &[AuditEntry]) -> Result<()>;
    fn user_by_name(&self, username: &str) -> Result<Option<User>>;
    fn user_by_id(&self, id: &str) -> Result<Option<User>>;
    fn users(&self) -> Result<Vec<User>>;
    /// Change an account; returns it as it is now (`NotFound` if there is none).
    fn update_user(&self, id: &str, change: &UserChange, audit: &[AuditEntry]) -> Result<User>;
    /// Delete an account with its roles, tokens and invite links and everything that names the person. The
    /// log keeps the pseudonymous id, which counts as "former user #n" from now on; returns n.
    fn delete_user(&self, id: &str, audit: &[AuditEntry]) -> Result<u64>;
    /// The deleted accounts: (id, n of "former user #n").
    fn former_users(&self) -> Result<Vec<(String, u64)>>;

    /// Add a model with its first snapshot (version 0) and `owner` as its owner, all or nothing.
    fn create_model(&self, model: &ModelInfo, owner: &str, file: &[u8], audit: &[AuditEntry]) -> Result<()>;
    fn model(&self, id: &str) -> Result<Option<ModelInfo>>;
    fn models(&self) -> Result<Vec<ModelInfo>>;
    /// The model's name changed (it is shown in lists).
    fn rename_model(&self, id: &str, name: &str) -> Result<()>;

    /// Who may do what with `model`: (user id, role).
    fn grants(&self, model: &str) -> Result<Vec<(String, Role)>>;
    /// The models `user` has a role on: (model id, role).
    fn grants_of(&self, user: &str) -> Result<Vec<(String, Role)>>;
    /// Give `user` `role` on `model`, or take every role away (`None`).
    fn set_grant(&self, model: &str, user: &str, role: Option<Role>, audit: &[AuditEntry]) -> Result<()>;
    fn role(&self, model: &str, user: &str) -> Result<Option<Role>> {
        Ok(self.grants(model)?.into_iter().find(|(u, _)| u == user).map(|(_, r)| r))
    }

    fn create_invite(&self, invite: &Invite, audit: &[AuditEntry]) -> Result<()>;
    /// Every invite of `model`, oldest first, also expired and used ones.
    fn invites(&self, model: &str) -> Result<Vec<Invite>>;
    fn invite_by_token(&self, token_hash: &str) -> Result<Option<Invite>>;
    /// `NotFound` if `model` has no such invite.
    fn delete_invite(&self, model: &str, id: &str, audit: &[AuditEntry]) -> Result<()>;
    /// Give `user` the invite's role and count the use, all or nothing; `false` (and nothing
    /// changes) when the invite is gone or was for one use and is used.
    fn use_invite(&self, id: &str, user: &str, audit: &[AuditEntry]) -> Result<bool>;

    fn create_token(&self, token: &AccessToken, audit: &[AuditEntry]) -> Result<()>;
    /// Every token of `user`, oldest first, also expired ones. They go with the account.
    fn tokens(&self, user: &str) -> Result<Vec<AccessToken>>;
    fn token_by_hash(&self, token_hash: &str) -> Result<Option<AccessToken>>;
    /// The token was used at `time`; nothing happens if it is gone.
    fn touch_token(&self, id: &str, time: i64) -> Result<()>;
    /// `NotFound` if `user` has no such token.
    fn delete_token(&self, user: &str, id: &str, audit: &[AuditEntry]) -> Result<()>;
    /// Delete every token of `user`; returns how many there were.
    fn delete_tokens(&self, user: &str) -> Result<usize>;

    /// Store a committed transaction; durable when this returns. Its `seq` must follow the last one.
    fn append(&self, model: &str, tx: &LoggedTransaction) -> Result<()> {
        self.append_request(model, tx, None)
    }
    /// As [`Store::append`], and what belongs to a request of `/api/v1`, all or nothing.
    fn append_request(&self, model: &str, tx: &LoggedTransaction, request: Option<&ApiRequest>) -> Result<()>;
    /// The transaction a request of `/api/v1` made under the id `tx`.
    fn answered(&self, model: &str, tx: &str) -> Result<Option<AnsweredRequest>>;
    /// The stored transactions with `seq` > `version`, oldest first.
    fn transactions_after(&self, model: &str, version: u64) -> Result<Vec<LoggedTransaction>>;

    /// As [`Store::transactions_after`], but at most `limit` of them.
    fn transactions_page(&self, model: &str, version: u64, limit: usize) -> Result<Vec<LoggedTransaction>> {
        let mut page = self.transactions_after(model, version)?;
        page.truncate(limit);
        Ok(page)
    }

    /// The ids of everyone with a transaction in the model's log, sorted.
    fn authors(&self, model: &str) -> Result<Vec<String>>;
    /// What `user` changed in `model`, oldest first.
    fn contributions(&self, model: &str, user: &str) -> Result<Vec<Contribution>> {
        let own = self.transactions_after(model, 0)?.into_iter().filter(|t| t.author == user);
        Ok(own.map(|t| Contribution { version: t.seq, time: t.time, label: t.label, kind: t.kind }).collect())
    }

    /// Store the model file at `version`; keeps version 0 and the latest [`KEEP_SNAPSHOTS`].
    fn put_snapshot(&self, model: &str, version: u64, file: &[u8]) -> Result<()>;
    fn latest_snapshot(&self, model: &str) -> Result<Option<Snapshot>>;

    /// Add to the audit log what is no change of the store; durable when this returns.
    fn audit(&self, entries: &[AuditEntry]) -> Result<()>;
    /// At most `limit` entries, the newest first. Does not hold up the calls that write.
    fn audit_log(&self, filter: &AuditFilter, limit: usize) -> Result<Vec<AuditRecord>>;
    /// Delete entries older than `before` (milliseconds since 1970), a part of them at a time; `false`: that
    /// was the last part.
    fn expire_audit(&self, before: i64) -> Result<bool>;
}

/// What [`Store::use_invite`] answers: `NotFound` is an invite that no longer works.
pub(crate) fn used(done: Result<()>) -> Result<bool> {
    match done {
        Err(StoreError::NotFound(_)) => Ok(false),
        done => done.map(|()| true),
    }
}

/// Which snapshot versions to drop so that 0 and the newest [`KEEP_SNAPSHOTS`] remain.
pub(crate) fn snapshots_to_drop(mut versions: Vec<u64>) -> Vec<u64> {
    versions.sort_unstable();
    versions.retain(|v| *v != 0);
    let keep_from = versions.len().saturating_sub(KEEP_SNAPSHOTS);
    versions.truncate(keep_from);
    versions
}

pub(crate) fn role_name(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Editor => "editor",
        Role::Viewer => "viewer",
    }
}

pub(crate) fn parse_role(text: &str) -> Result<Role> {
    match text {
        "owner" => Ok(Role::Owner),
        "editor" => Ok(Role::Editor),
        "viewer" => Ok(Role::Viewer),
        _ => Err(StoreError::Backend(format!("unknown role '{text}'"))),
    }
}
