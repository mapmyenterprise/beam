//! What the audit log keeps (story 74): who did what to accounts, access and data on this server, apart from
//! the history of the models.
//!
//! An entry has ids only, as the history does: no names, no addresses, nothing anyone typed and no secrets.
//! So a deleted user is a "former user" here, too, and an address is nowhere longer than in the server's own
//! log (stories 75 and 76).

use std::collections::BTreeMap;

use serde::de::value::{Error, StrDeserializer};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Serialize};

/// What happened. The names are stored and in exports: they do not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    SignIn,
    /// Also a wrong current password when changing it. `user`: whose account, if there is one of that name.
    SignInFailed,
    SignOut,
    PasswordChanged,
    PasswordReset,
    UserCreated,
    UserRenamed,
    UserDisabled,
    UserEnabled,
    UserDeleted,
    AdminGranted,
    AdminRevoked,
    /// `role` (or `none`) and what it `was`.
    RoleChanged,
    InviteCreated,
    InviteRevoked,
    InviteAccepted,
    TokenCreated,
    TokenRevoked,
    ModelCreated,
    /// The file, in the web app.
    ModelDownloaded,
    /// The file, over `/api/v1`.
    ModelExported,
    BackupMade,
    BackupFailed,
    BackupRestored,
    AuditExported,
    /// What the server has about `user`; `actor`: they themselves or an administrator.
    UserDataExported,
}

impl Event {
    pub fn name(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
    }

    pub fn parse(name: &str) -> Option<Event> {
        let name: StrDeserializer<'_, Error> = name.into_deserializer();
        Event::deserialize(name).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Milliseconds since 1970.
    pub time: i64,
    pub event: Event,
    /// Id of the user who did it; none: the server itself, or somebody not signed in.
    pub actor: Option<String>,
    /// Id of the user it was done to.
    pub user: Option<String>,
    pub model: Option<String>,
    /// The rest: ids, roles, versions, numbers.
    #[serde(default)]
    pub detail: BTreeMap<String, String>,
}

impl AuditEntry {
    /// Something `actor` does now.
    pub fn now(event: Event, actor: Option<&str>) -> AuditEntry {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        AuditEntry { time, event, actor: actor.map(String::from), user: None, model: None, detail: BTreeMap::new() }
    }

    pub fn user(mut self, id: &str) -> AuditEntry {
        self.user = Some(id.into());
        self
    }

    pub fn model(mut self, id: &str) -> AuditEntry {
        self.model = Some(id.into());
        self
    }

    pub fn with(mut self, key: &str, value: impl ToString) -> AuditEntry {
        self.detail.insert(key.into(), value.to_string());
        self
    }
}

/// An entry with its place in the log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub seq: u64,
    #[serde(flatten)]
    pub entry: AuditEntry,
}

/// Which entries; what is `None` or empty does not count.
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub events: Vec<Event>,
    /// Who did it, or to whom.
    pub user: Option<String>,
    pub model: Option<String>,
    /// Milliseconds since 1970, `to` not included.
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// Only what comes before this entry in the log.
    pub before: Option<u64>,
}

impl AuditFilter {
    pub(super) fn matches(&self, r: &AuditRecord) -> bool {
        let e = &r.entry;
        let same = |wanted: &Option<String>, have: &Option<String>| wanted.is_none() || wanted == have;
        (self.events.is_empty() || self.events.contains(&e.event))
            && (same(&self.user, &e.user) || same(&self.user, &e.actor))
            && same(&self.model, &e.model)
            && self.from.is_none_or(|t| e.time >= t)
            && self.to.is_none_or(|t| e.time < t)
            && self.before.is_none_or(|s| r.seq < s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_have_the_names_that_are_stored() {
        assert_eq!((Event::SignInFailed.name().as_str(), Event::parse("signInFailed")), ("signInFailed", Some(Event::SignInFailed)));
        assert_eq!(Event::parse("everything"), None);
    }
}
