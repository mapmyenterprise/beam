//! What the server knows about its backups (story 170): for the metrics and for administrators in the app.

use std::sync::Mutex;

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
