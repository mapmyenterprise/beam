//! Everything in memory: nothing survives the process. For tests and for trying the server out.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use archimate_core::edit::LoggedTransaction;
use archimate_core::sync::Role;

use super::*;

#[derive(Default)]
pub struct MemoryStore {
    data: Mutex<Data>,
    /// Tests: make `append`, `put_snapshot` and whatever is audited fail, as a full disk would.
    failing: AtomicBool,
}

#[derive(Default)]
struct Data {
    users: Vec<User>,
    /// Deleted accounts, the first is "former user #1".
    former: Vec<String>,
    models: Vec<ModelInfo>,
    invites: Vec<Invite>,
    tokens: Vec<AccessToken>,
    /// (model, user) → role
    grants: BTreeMap<(String, String), Role>,
    log: HashMap<String, Vec<LoggedTransaction>>,
    /// (model, transaction id)
    requests: HashMap<(String, String), AnsweredRequest>,
    snapshots: HashMap<String, BTreeMap<u64, Vec<u8>>>,
    audit: Vec<AuditRecord>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tests: from now on, writing transactions, snapshots and audit entries fails (`true`) or works again.
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    fn data(&self) -> std::sync::MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `f` with its audit entries: both or neither.
    fn change<T>(&self, audit: &[AuditEntry], f: impl FnOnce(&mut Data) -> Result<T>) -> Result<T> {
        if !audit.is_empty() {
            self.check_writable()?;
        }
        let mut d = self.data();
        let out = f(&mut d)?;
        for entry in audit {
            let seq = d.audit.last().map_or(0, |r| r.seq) + 1;
            d.audit.push(AuditRecord { seq, entry: entry.clone() });
        }
        Ok(out)
    }

    fn check_writable(&self) -> Result<()> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(StoreError::Backend("the store refuses writes (test)".into()));
        }
        Ok(())
    }
}

impl Store for MemoryStore {
    fn ping(&self) -> Result<()> {
        self.check_writable()
    }

    fn create_user(&self, user: &User, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            if d.users.iter().any(|u| u.username == user.username || u.id == user.id) {
                return Err(StoreError::Exists(user.username.clone()));
            }
            d.users.push(user.clone());
            Ok(())
        })
    }

    fn user_by_name(&self, username: &str) -> Result<Option<User>> {
        Ok(self.data().users.iter().find(|u| u.username == username).cloned())
    }

    fn user_by_id(&self, id: &str) -> Result<Option<User>> {
        Ok(self.data().users.iter().find(|u| u.id == id).cloned())
    }

    fn users(&self) -> Result<Vec<User>> {
        Ok(self.data().users.clone())
    }

    fn update_user(&self, id: &str, change: &UserChange, audit: &[AuditEntry]) -> Result<User> {
        self.change(audit, |d| {
            let user = d.users.iter_mut().find(|u| u.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            change.apply(user);
            Ok(user.clone())
        })
    }

    fn delete_user(&self, id: &str, audit: &[AuditEntry]) -> Result<u64> {
        self.change(audit, |d| {
            let at = d.users.iter().position(|u| u.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            d.users.remove(at);
            d.grants.retain(|(_, user), _| user != id);
            d.tokens.retain(|t| t.user != id);
            d.invites.retain(|i| i.created_by != id);
            d.former.push(id.to_string());
            Ok(d.former.len() as u64)
        })
    }

    fn former_users(&self) -> Result<Vec<(String, u64)>> {
        Ok(self.data().former.iter().zip(1..).map(|(id, n)| (id.clone(), n)).collect())
    }

    fn create_model(&self, model: &ModelInfo, owner: &str, file: &[u8], audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            if d.models.iter().any(|m| m.id == model.id) {
                return Err(StoreError::Exists(model.id.clone()));
            }
            d.models.push(model.clone());
            d.grants.insert((model.id.clone(), owner.to_string()), Role::Owner);
            d.snapshots.entry(model.id.clone()).or_default().insert(0, file.to_vec());
            Ok(())
        })
    }

    fn model(&self, id: &str) -> Result<Option<ModelInfo>> {
        Ok(self.data().models.iter().find(|m| m.id == id).cloned())
    }

    fn models(&self) -> Result<Vec<ModelInfo>> {
        Ok(self.data().models.clone())
    }

    fn rename_model(&self, id: &str, name: &str) -> Result<()> {
        let mut d = self.data();
        let m = d.models.iter_mut().find(|m| m.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
        m.name = name.to_string();
        Ok(())
    }

    fn grants(&self, model: &str) -> Result<Vec<(String, Role)>> {
        Ok(self.data().grants.iter().filter(|((m, _), _)| m == model).map(|((_, u), r)| (u.clone(), *r)).collect())
    }

    fn grants_of(&self, user: &str) -> Result<Vec<(String, Role)>> {
        Ok(self.data().grants.iter().filter(|((_, u), _)| u == user).map(|((m, _), r)| (m.clone(), *r)).collect())
    }

    fn set_grant(&self, model: &str, user: &str, role: Option<Role>, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            let key = (model.to_string(), user.to_string());
            match role {
                Some(role) => d.grants.insert(key, role),
                None => d.grants.remove(&key),
            };
            Ok(())
        })
    }

    fn create_invite(&self, invite: &Invite, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            d.invites.push(invite.clone());
            Ok(())
        })
    }

    fn invites(&self, model: &str) -> Result<Vec<Invite>> {
        Ok(self.data().invites.iter().filter(|i| i.model == model).cloned().collect())
    }

    fn invite_by_token(&self, token_hash: &str) -> Result<Option<Invite>> {
        Ok(self.data().invites.iter().find(|i| i.token_hash == token_hash).cloned())
    }

    fn delete_invite(&self, model: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            let at = d.invites.iter().position(|i| i.model == model && i.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            d.invites.remove(at);
            Ok(())
        })
    }

    fn use_invite(&self, id: &str, user: &str, audit: &[AuditEntry]) -> Result<bool> {
        used(self.change(audit, |d| {
            let invite = d.invites.iter_mut().find(|i| i.id == id && !(i.once && i.uses > 0)).ok_or_else(|| StoreError::NotFound(id.into()))?;
            invite.uses += 1;
            let (model, role) = (invite.model.clone(), invite.role);
            d.grants.insert((model, user.to_string()), role);
            Ok(())
        }))
    }

    fn create_token(&self, token: &AccessToken, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            d.tokens.push(token.clone());
            Ok(())
        })
    }

    fn tokens(&self, user: &str) -> Result<Vec<AccessToken>> {
        Ok(self.data().tokens.iter().filter(|t| t.user == user).cloned().collect())
    }

    fn token_by_hash(&self, token_hash: &str) -> Result<Option<AccessToken>> {
        Ok(self.data().tokens.iter().find(|t| t.token_hash == token_hash).cloned())
    }

    fn touch_token(&self, id: &str, time: i64) -> Result<()> {
        if let Some(t) = self.data().tokens.iter_mut().find(|t| t.id == id) {
            t.last_used = Some(time);
        }
        Ok(())
    }

    fn delete_token(&self, user: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |d| {
            let at = d.tokens.iter().position(|t| t.user == user && t.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
            d.tokens.remove(at);
            Ok(())
        })
    }

    fn delete_tokens(&self, user: &str) -> Result<usize> {
        let mut d = self.data();
        let before = d.tokens.len();
        d.tokens.retain(|t| t.user != user);
        Ok(before - d.tokens.len())
    }

    fn append_request(&self, model: &str, tx: &LoggedTransaction, request: Option<&ApiRequest>) -> Result<()> {
        self.check_writable()?;
        let mut d = self.data();
        let log = d.log.entry(model.to_string()).or_default();
        if let Some(last) = log.last() {
            if tx.seq != last.seq + 1 {
                return Err(StoreError::Backend(format!("transaction {} does not follow {}", tx.seq, last.seq)));
            }
        }
        log.push(tx.clone());
        if let Some(request) = request {
            let answered = AnsweredRequest { version: tx.seq, author: tx.author.clone(), label: tx.label.clone(), request: request.clone() };
            d.requests.insert((model.to_string(), tx.id.clone()), answered);
        }
        Ok(())
    }

    fn answered(&self, model: &str, tx: &str) -> Result<Option<AnsweredRequest>> {
        Ok(self.data().requests.get(&(model.to_string(), tx.to_string())).cloned())
    }

    fn transactions_after(&self, model: &str, version: u64) -> Result<Vec<LoggedTransaction>> {
        Ok(self.data().log.get(model).map(|log| log.iter().filter(|t| t.seq > version).cloned().collect()).unwrap_or_default())
    }

    fn authors(&self, model: &str) -> Result<Vec<String>> {
        let authors: std::collections::BTreeSet<String> = self.data().log.get(model).into_iter().flatten().map(|t| t.author.clone()).collect();
        Ok(authors.into_iter().collect())
    }

    fn put_snapshot(&self, model: &str, version: u64, file: &[u8]) -> Result<()> {
        self.check_writable()?;
        let mut d = self.data();
        let snapshots = d.snapshots.entry(model.to_string()).or_default();
        snapshots.insert(version, file.to_vec());
        for v in snapshots_to_drop(snapshots.keys().copied().collect()) {
            snapshots.remove(&v);
        }
        Ok(())
    }

    fn latest_snapshot(&self, model: &str) -> Result<Option<Snapshot>> {
        Ok(self.data().snapshots.get(model).and_then(|s| s.iter().next_back()).map(|(v, f)| Snapshot { version: *v, file: f.clone() }))
    }

    fn audit(&self, entries: &[AuditEntry]) -> Result<()> {
        self.change(entries, |_| Ok(()))
    }

    fn audit_log(&self, filter: &AuditFilter, limit: usize) -> Result<Vec<AuditRecord>> {
        Ok(self.data().audit.iter().rev().filter(|r| filter.matches(r)).take(limit).cloned().collect())
    }

    fn expire_audit(&self, before: i64) -> Result<bool> {
        self.data().audit.retain(|r| r.entry.time >= before);
        Ok(false)
    }
}
