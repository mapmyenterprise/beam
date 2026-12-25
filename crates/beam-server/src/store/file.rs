//! Plain files in one folder, for machines where SQLite cannot be compiled (no C compiler):
//!
//! ```text
//! <data_dir>/store.json                       users, models, grants, invites, tokens (rewritten whole, atomically)
//! <data_dir>/audit.jsonl                      the audit log, one entry per line, appended and synced
//! <data_dir>/models/<id>/log.jsonl            one transaction per line, appended and synced
//! <data_dir>/models/<id>/snapshot-<v>.archimate
//! ```
//!
//! `store.json` carries `beamFormat`: a newer one is refused, an older one is copied to
//! `store.json.v<n>.bak` before it is migrated (forward-only). One server per folder.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use archimate_core::edit::LoggedTransaction;
use archimate_core::sync::Role;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::*;

/// Format of `store.json`. 2 (0.3.0): disabled accounts, last sign-in, former users, invites; all of
/// them are missing in format 1 and read as empty. 3 (0.5.0): personal access tokens, as well.
/// 4 (0.5.0): `audit.jsonl`, a file of its own; a server that does not know it would leave a gap in it.
pub const FILE_FORMAT: u32 = 4;
const KIND: &str = "beam-server-store";

pub struct FileStore {
    dir: PathBuf,
    index: Mutex<Index>,
    /// The last `seq` in each model's log (read once, then kept up to date by `append`).
    last_seq: Mutex<HashMap<String, u64>>,
    /// The last `seq` in the audit log; locked after `index`.
    audit_seq: Mutex<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    beam_format: u32,
    kind: String,
    users: Vec<User>,
    models: Vec<ModelInfo>,
    grants: Vec<Grant>,
    /// Ids of deleted accounts, the first is "former user #1".
    #[serde(default)]
    former_users: Vec<String>,
    #[serde(default)]
    invites: Vec<Invite>,
    #[serde(default)]
    tokens: Vec<AccessToken>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Grant {
    model: String,
    user: String,
    role: String,
}

/// A line of `log.jsonl`: a transaction, with one more field if it came over `/api/v1`.
#[derive(Serialize)]
struct Line<'a> {
    #[serde(flatten)]
    transaction: &'a LoggedTransaction,
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<&'a ApiRequest>,
}

/// What [`Store::answered`] needs of a line.
#[derive(Deserialize)]
struct RequestOnly {
    seq: u64,
    id: String,
    author: String,
    label: String,
    #[serde(default)]
    request: Option<ApiRequest>,
}

impl FileStore {
    /// Open the store in `dir`, creating it when it is new.
    pub fn open(dir: &Path) -> Result<FileStore> {
        fs::create_dir_all(dir.join("models")).map_err(backend)?;
        let path = dir.join("store.json");
        let index = if path.exists() {
            let text = fs::read_to_string(&path).map_err(backend)?;
            let index: Index = serde_json::from_str(&text).map_err(|e| StoreError::Backend(format!("{}: {e}", path.display())))?;
            if index.kind != KIND {
                return Err(StoreError::Backend(format!("{} is not a Beam server store", path.display())));
            }
            if index.beam_format > FILE_FORMAT {
                return Err(StoreError::Backend(format!(
                    "{} has format {}, newer than this server ({FILE_FORMAT}); restore the backup made before the upgrade or run the newer server",
                    path.display(),
                    index.beam_format
                )));
            }
            if index.beam_format < FILE_FORMAT {
                // Forward-only migrations start here; keep the old file first.
                fs::copy(&path, dir.join(format!("store.json.v{}.bak", index.beam_format))).map_err(backend)?;
            }
            index
        } else {
            Index {
                beam_format: FILE_FORMAT,
                kind: KIND.into(),
                users: Vec::new(),
                models: Vec::new(),
                grants: Vec::new(),
                former_users: Vec::new(),
                invites: Vec::new(),
                tokens: Vec::new(),
            }
        };
        let store = FileStore { dir: dir.to_path_buf(), index: Mutex::new(index), last_seq: Mutex::new(HashMap::new()), audit_seq: Mutex::new(0) };
        *store.audit_seq() = store.read_lines::<AuditRecord>(&store.audit_path())?.last().map_or(0, |r| r.seq);
        store.save(&store.index())?;
        Ok(store)
    }

    fn index(&self) -> std::sync::MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Write `store.json` through a temporary file, so a crash leaves the old or the new one.
    fn save(&self, index: &Index) -> Result<()> {
        let mut index = index.clone();
        index.beam_format = FILE_FORMAT;
        let tmp = self.dir.join("store.json.tmp");
        let mut f = File::create(&tmp).map_err(backend)?;
        f.write_all(serde_json::to_string_pretty(&index).map_err(backend)?.as_bytes()).map_err(backend)?;
        f.sync_all().map_err(backend)?;
        drop(f);
        fs::rename(&tmp, self.dir.join("store.json")).map_err(backend)
    }

    /// Change `store.json`: written first, then valid here; an error changes nothing. Its audit entries are
    /// written before and taken back if that fails. A crash in between leaves an entry for something that did
    /// not happen, never the other way round.
    fn change<T>(&self, audit: &[AuditEntry], f: impl FnOnce(&mut Index) -> Result<T>) -> Result<T> {
        let mut index = self.index();
        let mut next = index.clone();
        let out = f(&mut next)?;
        let before = self.append_audit(audit)?;
        if let Err(e) = self.save(&next) {
            self.cut_audit(before);
            return Err(e);
        }
        *index = next;
        Ok(out)
    }

    fn audit_path(&self) -> PathBuf {
        self.dir.join("audit.jsonl")
    }

    fn audit_seq(&self) -> std::sync::MutexGuard<'_, u64> {
        self.audit_seq.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Append to the audit log (the caller holds the index lock), all or nothing; its length and last `seq` before.
    fn append_audit(&self, entries: &[AuditEntry]) -> Result<Option<(u64, u64)>> {
        if entries.is_empty() {
            return Ok(None);
        }
        let mut seq = self.audit_seq();
        let mut text = String::new();
        for (entry, seq) in entries.iter().zip(*seq + 1..) {
            text.push_str(&serde_json::to_string(&AuditRecord { seq, entry: entry.clone() }).map_err(backend)?);
            text.push('\n');
        }
        let mut f = OpenOptions::new().create(true).append(true).open(self.audit_path()).map_err(backend)?;
        let before = (f.metadata().map_err(backend)?.len(), *seq);
        *seq += entries.len() as u64;
        if let Err(e) = f.write_all(text.as_bytes()).and_then(|()| f.sync_data()) {
            drop(seq);
            self.cut_audit(Some(before));
            return Err(backend(e));
        }
        Ok(Some(before))
    }

    fn cut_audit(&self, before: Option<(u64, u64)>) {
        let Some((length, seq)) = before else { return };
        match OpenOptions::new().write(true).open(self.audit_path()).and_then(|f| f.set_len(length)) {
            Ok(()) => *self.audit_seq() = seq,
            Err(e) => tracing::error!(error = %e, "the audit log has an entry for something that failed"),
        }
    }

    fn model_dir(&self, model: &str) -> Result<PathBuf> {
        if model.is_empty() || !model.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(StoreError::Backend(format!("bad model id '{model}'")));
        }
        Ok(self.dir.join("models").join(model))
    }

    fn snapshot_versions(dir: &Path) -> Result<Vec<u64>> {
        let mut out = Vec::new();
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(backend(e)),
        };
        for entry in entries {
            let name = entry.map_err(backend)?.file_name().to_string_lossy().to_string();
            if let Some(v) = name.strip_prefix("snapshot-").and_then(|n| n.strip_suffix(".archimate")).and_then(|n| n.parse().ok()) {
                out.push(v);
            }
        }
        out.sort_unstable();
        Ok(out)
    }

    fn snapshot_path(dir: &Path, version: u64) -> PathBuf {
        dir.join(format!("snapshot-{version:020}.archimate"))
    }

    /// The whole log of `model` (the caller holds the index lock). A last line without its
    /// newline is a write that a crash cut off (it was never acknowledged): it is removed from
    /// the file.
    fn read_log<T: DeserializeOwned>(&self, model: &str) -> Result<Vec<T>> {
        self.read_lines(&self.model_dir(model)?.join("log.jsonl"))
    }

    fn read_lines<T: DeserializeOwned>(&self, path: &Path) -> Result<Vec<T>> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(backend(e)),
        };
        let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        if complete < bytes.len() {
            tracing::warn!(file = %path.display(), dropped = bytes.len() - complete, "removing a cut-off last line");
            OpenOptions::new().write(true).open(path).and_then(|f| f.set_len(complete as u64)).map_err(backend)?;
        }
        let text = std::str::from_utf8(&bytes[..complete]).map_err(backend)?;
        text.lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(n, line)| serde_json::from_str(line).map_err(|e| StoreError::Backend(format!("{} line {}: {e}", path.display(), n + 1))))
            .collect()
    }
}

impl Store for FileStore {
    fn ping(&self) -> Result<()> {
        let _guard = self.index();
        let probe = self.dir.join("ready.probe");
        fs::write(&probe, b"ok").map_err(backend)?;
        fs::remove_file(&probe).map_err(backend)
    }

    fn create_user(&self, user: &User, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            if index.users.iter().any(|u| u.username == user.username || u.id == user.id) {
                return Err(StoreError::Exists(user.username.clone()));
            }
            index.users.push(user.clone());
            Ok(())
        })
    }

    fn user_by_name(&self, username: &str) -> Result<Option<User>> {
        Ok(self.index().users.iter().find(|u| u.username == username).cloned())
    }

    fn user_by_id(&self, id: &str) -> Result<Option<User>> {
        Ok(self.index().users.iter().find(|u| u.id == id).cloned())
    }

    fn users(&self) -> Result<Vec<User>> {
        Ok(self.index().users.clone())
    }

    fn update_user(&self, id: &str, change: &UserChange, audit: &[AuditEntry]) -> Result<User> {
        self.change(audit, |index| {
            let user = index.users.iter_mut().find(|u| u.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            change.apply(user);
            Ok(user.clone())
        })
    }

    fn delete_user(&self, id: &str, audit: &[AuditEntry]) -> Result<u64> {
        self.change(audit, |index| {
            let at = index.users.iter().position(|u| u.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            index.users.remove(at);
            index.grants.retain(|g| g.user != id);
            index.tokens.retain(|t| t.user != id);
            index.invites.retain(|i| i.created_by != id);
            index.former_users.push(id.to_string());
            Ok(index.former_users.len() as u64)
        })
    }

    fn former_users(&self) -> Result<Vec<(String, u64)>> {
        Ok(self.index().former_users.iter().zip(1..).map(|(id, n)| (id.clone(), n)).collect())
    }

    fn create_model(&self, model: &ModelInfo, owner: &str, file: &[u8], audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            if index.models.iter().any(|m| m.id == model.id) {
                return Err(StoreError::Exists(model.id.clone()));
            }
            let dir = self.model_dir(&model.id)?;
            fs::create_dir_all(&dir).map_err(backend)?;
            write_synced(&Self::snapshot_path(&dir, 0), file)?;
            index.models.push(model.clone());
            index.grants.push(Grant { model: model.id.clone(), user: owner.to_string(), role: role_name(Role::Owner).into() });
            Ok(())
        })
    }

    fn model(&self, id: &str) -> Result<Option<ModelInfo>> {
        Ok(self.index().models.iter().find(|m| m.id == id).cloned())
    }

    fn models(&self) -> Result<Vec<ModelInfo>> {
        Ok(self.index().models.clone())
    }

    fn rename_model(&self, id: &str, name: &str) -> Result<()> {
        let mut index = self.index();
        let mut next = index.clone();
        next.models.iter_mut().find(|m| m.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?.name = name.to_string();
        self.save(&next)?;
        *index = next;
        Ok(())
    }

    fn grants(&self, model: &str) -> Result<Vec<(String, Role)>> {
        self.index().grants.iter().filter(|g| g.model == model).map(|g| Ok((g.user.clone(), parse_role(&g.role)?))).collect()
    }

    fn grants_of(&self, user: &str) -> Result<Vec<(String, Role)>> {
        self.index().grants.iter().filter(|g| g.user == user).map(|g| Ok((g.model.clone(), parse_role(&g.role)?))).collect()
    }

    fn set_grant(&self, model: &str, user: &str, role: Option<Role>, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            index.grants.retain(|g| !(g.model == model && g.user == user));
            if let Some(role) = role {
                index.grants.push(Grant { model: model.into(), user: user.into(), role: role_name(role).into() });
            }
            Ok(())
        })
    }

    fn create_invite(&self, invite: &Invite, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            index.invites.push(invite.clone());
            Ok(())
        })
    }

    fn invites(&self, model: &str) -> Result<Vec<Invite>> {
        Ok(self.index().invites.iter().filter(|i| i.model == model).cloned().collect())
    }

    fn invite_by_token(&self, token_hash: &str) -> Result<Option<Invite>> {
        Ok(self.index().invites.iter().find(|i| i.token_hash == token_hash).cloned())
    }

    fn delete_invite(&self, model: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            let at = index.invites.iter().position(|i| i.model == model && i.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            index.invites.remove(at);
            Ok(())
        })
    }

    fn use_invite(&self, id: &str, user: &str, audit: &[AuditEntry]) -> Result<bool> {
        used(self.change(audit, |index| {
            let invite = index.invites.iter_mut().find(|i| i.id == id && !(i.once && i.uses > 0)).ok_or_else(|| StoreError::NotFound(id.into()))?;
            invite.uses += 1;
            let grant = Grant { model: invite.model.clone(), user: user.into(), role: role_name(invite.role).into() };
            index.grants.retain(|g| !(g.model == grant.model && g.user == grant.user));
            index.grants.push(grant);
            Ok(())
        }))
    }

    fn create_token(&self, token: &AccessToken, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            index.tokens.push(token.clone());
            Ok(())
        })
    }

    fn tokens(&self, user: &str) -> Result<Vec<AccessToken>> {
        Ok(self.index().tokens.iter().filter(|t| t.user == user).cloned().collect())
    }

    fn token_by_hash(&self, token_hash: &str) -> Result<Option<AccessToken>> {
        Ok(self.index().tokens.iter().find(|t| t.token_hash == token_hash).cloned())
    }

    fn touch_token(&self, id: &str, time: i64) -> Result<()> {
        self.change(&[], |index| {
            if let Some(t) = index.tokens.iter_mut().find(|t| t.id == id) {
                t.last_used = Some(time);
            }
            Ok(())
        })
    }

    fn delete_token(&self, user: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |index| {
            let at = index.tokens.iter().position(|t| t.user == user && t.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            index.tokens.remove(at);
            Ok(())
        })
    }

    fn delete_tokens(&self, user: &str) -> Result<usize> {
        let count = self.tokens(user)?.len();
        if count > 0 {
            self.change(&[], |index| {
                index.tokens.retain(|t| t.user != user);
                Ok(())
            })?;
        }
        Ok(count)
    }

    fn append_request(&self, model: &str, tx: &LoggedTransaction, request: Option<&ApiRequest>) -> Result<()> {
        let _guard = self.index();
        let mut last_seq = self.last_seq.lock().unwrap_or_else(|e| e.into_inner());
        let last = match last_seq.get(model) {
            Some(seq) => Some(*seq),
            None => self.read_log::<LoggedTransaction>(model)?.last().map(|t| t.seq),
        };
        if let Some(last) = last {
            if tx.seq != last + 1 {
                return Err(StoreError::Backend(format!("transaction {} does not follow {last}", tx.seq)));
            }
        }
        let dir = self.model_dir(model)?;
        fs::create_dir_all(&dir).map_err(backend)?;
        let mut line = serde_json::to_string(&Line { transaction: tx, request }).map_err(backend)?;
        line.push('\n');
        let mut f = OpenOptions::new().create(true).append(true).open(dir.join("log.jsonl")).map_err(backend)?;
        f.write_all(line.as_bytes()).map_err(backend)?;
        f.sync_data().map_err(backend)?;
        last_seq.insert(model.to_string(), tx.seq);
        Ok(())
    }

    fn answered(&self, model: &str, tx: &str) -> Result<Option<AnsweredRequest>> {
        let _guard = self.index();
        let log: Vec<RequestOnly> = self.read_log(model)?;
        let found = log.into_iter().filter(|l| l.id == tx).find_map(|l| Some((l.seq, l.author, l.label, l.request?)));
        Ok(found.map(|(version, author, label, request)| AnsweredRequest { version, author, label, request }))
    }

    fn transactions_after(&self, model: &str, version: u64) -> Result<Vec<LoggedTransaction>> {
        let _guard = self.index();
        let mut log: Vec<LoggedTransaction> = self.read_log(model)?;
        log.retain(|t| t.seq > version);
        Ok(log)
    }

    fn authors(&self, model: &str) -> Result<Vec<String>> {
        let _guard = self.index();
        let authors: std::collections::BTreeSet<String> = self.read_log::<LoggedTransaction>(model)?.into_iter().map(|t| t.author).collect();
        Ok(authors.into_iter().collect())
    }

    fn put_snapshot(&self, model: &str, version: u64, file: &[u8]) -> Result<()> {
        let _guard = self.index();
        let dir = self.model_dir(model)?;
        fs::create_dir_all(&dir).map_err(backend)?;
        write_synced(&Self::snapshot_path(&dir, version), file)?;
        for v in snapshots_to_drop(Self::snapshot_versions(&dir)?) {
            fs::remove_file(Self::snapshot_path(&dir, v)).map_err(backend)?;
        }
        Ok(())
    }

    fn latest_snapshot(&self, model: &str) -> Result<Option<Snapshot>> {
        let _guard = self.index();
        let dir = self.model_dir(model)?;
        let Some(version) = Self::snapshot_versions(&dir)?.pop() else { return Ok(None) };
        let file = fs::read(Self::snapshot_path(&dir, version)).map_err(backend)?;
        Ok(Some(Snapshot { version, file }))
    }

    fn audit(&self, entries: &[AuditEntry]) -> Result<()> {
        let _guard = self.index();
        self.append_audit(entries).map(drop)
    }

    fn audit_log(&self, filter: &AuditFilter, limit: usize) -> Result<Vec<AuditRecord>> {
        // Without the lock, line by line: a last one without its newline is just being written.
        let file = match File::open(self.audit_path()) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(backend(e)),
        };
        let mut last = VecDeque::new();
        let (mut reader, mut line) = (BufReader::new(file), String::new());
        while reader.read_line(&mut line).map_err(backend)? > 0 && line.ends_with('\n') {
            let record: AuditRecord = serde_json::from_str(&line).map_err(|e| StoreError::Backend(format!("audit.jsonl: {e}")))?;
            line.clear();
            if filter.matches(&record) {
                last.push_front(record);
                last.truncate(limit);
            }
        }
        Ok(last.into())
    }

    fn expire_audit(&self, before: i64) -> Result<bool> {
        let _guard = self.index();
        let path = self.audit_path();
        let mut records: Vec<AuditRecord> = match File::open(&path) {
            // The first line tells whether there is anything to do.
            Ok(f) => {
                let first = BufReader::new(f).lines().next().transpose().map_err(backend)?;
                match first.map(|l| serde_json::from_str::<AuditRecord>(&l)).transpose().map_err(backend)? {
                    Some(r) if r.entry.time < before => self.read_lines(&path)?,
                    _ => return Ok(false),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(backend(e)),
        };
        records.retain(|r| r.entry.time >= before);
        let mut text = String::new();
        for r in &records {
            text.push_str(&serde_json::to_string(r).map_err(backend)?);
            text.push('\n');
        }
        write_synced(&path, text.as_bytes())?;
        Ok(false)
    }
}

/// Write a file completely before it gets its name: a crash never leaves half a snapshot.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp).map_err(backend)?;
    f.write_all(bytes).map_err(backend)?;
    f.sync_all().map_err(backend)?;
    drop(f);
    fs::rename(&tmp, path).map_err(backend)
}
