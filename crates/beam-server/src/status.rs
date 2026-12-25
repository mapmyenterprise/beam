//! What the server knows about its backups (story 170): for the metrics and for administrators in the app.
//! `/readyz` does not ask it: an orchestrator must not take a working server down for a missing backup.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::api::{now_ms, ApiError, ApiResult, Caller};
use crate::App;

/// The last good backup may be this old, or the server run this long without one.
const OLD: Duration = Duration::from_secs(2 * 86_400);

/// How the daily backup is doing, kept up to date by its schedule.
#[derive(Debug, Clone, Default)]
pub struct Backups {
    /// Seconds since 1970, of the newest good backup in the folder, whoever made it.
    pub last_good: Option<i64>,
    /// Models that could not be read for it.
    pub unreadable: Vec<String>,
    /// The last attempt failed, and there is no newer backup since: when (seconds since 1970) and why.
    pub failure: Option<(i64, String)>,
}

impl Backups {
    /// Why an administrator should look, at `now` (seconds since 1970) on a server that runs for `up`.
    pub fn warning(&self, now: i64, up: Duration) -> Option<&'static str> {
        let old = match self.last_good {
            Some(time) => now - time > OLD.as_secs() as i64,
            None => up > OLD,
        };
        match self {
            b if b.failure.is_some() => Some("failed"),
            _ if old => Some("old"),
            b if !b.unreadable.is_empty() => Some("unreadable"),
            _ => None,
        }
    }
}

/// `GET /api/status` (admin): how the backups and the audit log are doing. `backup.warning` is `failed`, `old`,
/// `unreadable` or null; `auditLost`: when an entry could last not be written. Times in milliseconds.
pub async fn status(State(app): State<App>, Caller(user): Caller) -> ApiResult<Json<Value>> {
    if !user.admin {
        return Err(ApiError::forbidden("Only an administrator can see the server's status"));
    }
    let configured = app.config.backup_dir.is_some();
    let b = app.backups.get();
    let failure = b.failure.as_ref().map(|(time, message)| json!({ "time": time * 1000, "message": message }));
    let warning = if configured { b.warning(now_ms() / 1000, app.started.elapsed()) } else { None };
    let backup =
        json!({ "configured": configured, "lastGood": b.last_good.map(|t| t * 1000), "failure": failure, "unreadable": b.unreadable, "warning": warning });
    Ok(Json(json!({ "backup": backup, "auditLost": app.audit.lost() })))
}

/// When this server started.
pub struct Started(Instant);

impl Default for Started {
    fn default() -> Started {
        Started(Instant::now())
    }
}

impl Started {
    pub fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
}

#[derive(Debug, Default)]
pub struct BackupState(Mutex<Backups>);

impl BackupState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Backups> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self) -> Backups {
        self.lock().clone()
    }

    /// The newest good backup in the folder.
    pub fn found(&self, newest: Option<(i64, Vec<String>)>) {
        let mut b = self.lock();
        let (time, unreadable) = newest.map_or((None, Vec::new()), |(t, u)| (Some(t), u));
        // Compared with the backup before, not with the time of the failure: one made by command can have
        // begun before the daily one failed because of it.
        if time > b.last_good {
            b.failure = None;
        }
        (b.last_good, b.unreadable) = (time, unreadable);
    }

    pub fn failed(&self, time: i64, why: String) {
        self.lock().failure = Some((time, why));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_for_an_old_backup_a_failed_one_and_an_incomplete_one() {
        const HOUR: i64 = 3600;
        let up = Duration::from_secs(60);
        let good = |hours: i64| Backups { last_good: Some(1_000_000 * HOUR - hours * HOUR), ..Backups::default() };
        let now = 1_000_000 * HOUR;
        assert_eq!((good(1).warning(now, up), good(48).warning(now, up), good(49).warning(now, up)), (None, None, Some("old")));
        // None yet: the first is being made. After two days it is not.
        let none = Backups::default();
        assert_eq!((none.warning(now, up), none.warning(now, OLD + up)), (None, Some("old")));
        let failed = |b: Backups| Backups { failure: Some((now, "full".into())), ..b };
        assert_eq!((failed(good(1)).warning(now, up), failed(good(49)).warning(now, up)), (Some("failed"), Some("failed")));
        assert_eq!(Backups { unreadable: vec!["A".into()], ..good(1) }.warning(now, up), Some("unreadable"));
    }

    #[test]
    fn a_failure_holds_until_there_is_another_backup() {
        let state = BackupState::default();
        state.found(Some((100, vec![])));
        state.failed(200, "full".into());
        state.found(Some((100, vec![])));
        assert_eq!(state.get().failure, Some((200, "full".into())), "the same backup as before");
        // Made by command, begun before the failure.
        state.found(Some((190, vec!["A".into()])));
        let b = state.get();
        assert_eq!((b.last_good, b.failure, b.unreadable), (Some(190), None, vec!["A".into()]));
    }
}
