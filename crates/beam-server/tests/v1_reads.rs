//! How often a request of `/api/v1` looks into the store. With the file store a look into a history reads all of it.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

use archimate_core::edit::{Command, LoggedTransaction};
use archimate_core::sync::{ClientMsg, Role, ServerMsg};
use beam_server::store::*;
use beam_server::v1::WORKERS;
use beam_server::Config;
use common::*;
use serde_json::json;

/// A memory store that counts.
struct Counting {
    inner: MemoryStore,
    /// Reads of a history.
    pages: AtomicUsize,
    /// Reads of the names of all accounts.
    names: AtomicUsize,
}

impl Store for Counting {
    fn ping(&self) -> Result<()> {
        self.inner.ping()
    }
    fn create_user(&self, user: &User, audit: &[AuditEntry]) -> Result<()> {
        self.inner.create_user(user, audit)
    }
    fn user_by_name(&self, username: &str) -> Result<Option<User>> {
        self.inner.user_by_name(username)
    }
    fn user_by_id(&self, id: &str) -> Result<Option<User>> {
        self.inner.user_by_id(id)
    }
    fn users(&self) -> Result<Vec<User>> {
        self.inner.users()
    }
    fn update_user(&self, id: &str, change: &UserChange, audit: &[AuditEntry]) -> Result<User> {
        self.inner.update_user(id, change, audit)
    }
    fn delete_user(&self, id: &str, audit: &[AuditEntry]) -> Result<u64> {
        self.inner.delete_user(id, audit)
    }
    fn former_users(&self) -> Result<Vec<(String, u64)>> {
        self.names.fetch_add(1, SeqCst);
        // Long enough that every stream is there before the first has them.
        std::thread::sleep(Duration::from_millis(30));
        self.inner.former_users()
    }
    fn create_model(&self, model: &ModelInfo, owner: &str, file: &[u8], audit: &[AuditEntry]) -> Result<()> {
        self.inner.create_model(model, owner, file, audit)
    }
    fn model(&self, id: &str) -> Result<Option<ModelInfo>> {
        self.inner.model(id)
    }
    fn models(&self) -> Result<Vec<ModelInfo>> {
        self.inner.models()
    }
    fn rename_model(&self, id: &str, name: &str) -> Result<()> {
        self.inner.rename_model(id, name)
    }
    fn grants(&self, model: &str) -> Result<Vec<(String, Role)>> {
        self.inner.grants(model)
    }
    fn grants_of(&self, user: &str) -> Result<Vec<(String, Role)>> {
        self.inner.grants_of(user)
    }
    fn set_grant(&self, model: &str, user: &str, role: Option<Role>, audit: &[AuditEntry]) -> Result<()> {
        self.inner.set_grant(model, user, role, audit)
    }
    fn role(&self, model: &str, user: &str) -> Result<Option<Role>> {
        self.inner.role(model, user)
    }
    fn create_invite(&self, invite: &Invite, audit: &[AuditEntry]) -> Result<()> {
        self.inner.create_invite(invite, audit)
    }
    fn invites(&self, model: &str) -> Result<Vec<Invite>> {
        self.inner.invites(model)
    }
    fn invite_by_token(&self, token_hash: &str) -> Result<Option<Invite>> {
        self.inner.invite_by_token(token_hash)
    }
    fn delete_invite(&self, model: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.inner.delete_invite(model, id, audit)
    }
    fn use_invite(&self, id: &str, user: &str, audit: &[AuditEntry]) -> Result<bool> {
        self.inner.use_invite(id, user, audit)
    }
    fn create_token(&self, token: &AccessToken, audit: &[AuditEntry]) -> Result<()> {
        self.inner.create_token(token, audit)
    }
    fn tokens(&self, user: &str) -> Result<Vec<AccessToken>> {
        self.inner.tokens(user)
    }
    fn token_by_hash(&self, token_hash: &str) -> Result<Option<AccessToken>> {
        self.inner.token_by_hash(token_hash)
    }
    fn touch_token(&self, id: &str, time: i64) -> Result<()> {
        self.inner.touch_token(id, time)
    }
    fn delete_token(&self, user: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.inner.delete_token(user, id, audit)
    }
    fn delete_tokens(&self, user: &str) -> Result<usize> {
        self.inner.delete_tokens(user)
    }
    fn append(&self, model: &str, tx: &LoggedTransaction) -> Result<()> {
        self.inner.append(model, tx)
    }
    fn append_request(&self, model: &str, tx: &LoggedTransaction, request: Option<&ApiRequest>) -> Result<()> {
        self.inner.append_request(model, tx, request)
    }
    fn answered(&self, model: &str, tx: &str) -> Result<Option<AnsweredRequest>> {
        self.inner.answered(model, tx)
    }
    fn transactions_after(&self, model: &str, version: u64) -> Result<Vec<LoggedTransaction>> {
        self.pages.fetch_add(1, SeqCst);
        self.inner.transactions_after(model, version)
    }
    fn transactions_page(&self, model: &str, version: u64, limit: usize) -> Result<Vec<LoggedTransaction>> {
        self.pages.fetch_add(1, SeqCst);
        self.inner.transactions_page(model, version, limit)
    }
    fn authors(&self, model: &str) -> Result<Vec<String>> {
        self.inner.authors(model)
    }
    fn contributions(&self, model: &str, user: &str) -> Result<Vec<Contribution>> {
        self.inner.contributions(model, user)
    }
    fn put_snapshot(&self, model: &str, version: u64, file: &[u8]) -> Result<()> {
        self.inner.put_snapshot(model, version, file)
    }
    fn latest_snapshot(&self, model: &str) -> Result<Option<Snapshot>> {
        self.inner.latest_snapshot(model)
    }
    fn audit(&self, entries: &[AuditEntry]) -> Result<()> {
        self.inner.audit(entries)
    }
    fn audit_log(&self, filter: &AuditFilter, limit: usize) -> Result<Vec<AuditRecord>> {
        self.inner.audit_log(filter, limit)
    }
    fn expire_audit(&self, before: i64) -> Result<bool> {
        self.inner.expire_audit(before)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_and_a_live_event_read_the_store_once() {
    const LISTENERS: usize = 8;
    let store = Arc::new(Counting { inner: MemoryStore::new(), pages: AtomicUsize::new(0), names: AtomicUsize::new(0) });
    let server = beam_server::spawn(Config { metrics_listen: Some("127.0.0.1:0".into()), ..config() }, store.clone()).await.unwrap();
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (_, token) = make_token(addr, &admin).await;
    let (mut ws, _, state) = joined(addr, &model, &admin, None).await;
    let id = element(&snapshot_model(&state).1, "Customer");
    let mut base = 0;
    let mut rename = async || {
        let command = Box::new(Command::Rename { id: id.clone(), name: format!("Client {base}") });
        send(&mut ws, &ClientMsg::Submit { tx: format!("tx-{base}"), base, ids: None, command }).await;
        while !matches!(recv(&mut ws).await, ServerMsg::Ack { .. }) {}
        base += 1;
    };
    for _ in 0..4 {
        rename().await;
    }

    // One look for every page: from the beginning, from a version, the last one, and the empty one after it.
    for (since, limit, versions) in [(0, 2, vec![1, 2]), (1, 2, vec![2, 3]), (2, 100, vec![3, 4]), (3, 1, vec![4]), (4, 2, vec![])] {
        let before = store.pages.load(SeqCst);
        let page = api(addr, &token, &format!("/models/{model}/transactions?since={since}&limit={limit}")).await.json();
        let found: Vec<u64> = page["transactions"].as_array().unwrap().iter().map(|t| t["version"].as_u64().unwrap()).collect();
        assert_eq!((found, &page["more"]), (versions.clone(), &json!(versions.last().is_some_and(|v| *v < 4))), "since {since}");
        assert_eq!(store.pages.load(SeqCst) - before, 1, "since {since}");
    }

    // While all workers are busy an event waits, and then the names are read once for all who listen.
    let path = format!("/api/v1/models/{model}/events");
    let bearer = format!("Bearer {token}");
    let streams: Vec<_> = (0..LISTENERS)
        .map(|_| {
            let (path, bearer) = (path.clone(), bearer.clone());
            tokio::spawn(async move { stream_until(addr, &path, &[("authorization", &bearer)], "event: transaction").await.1 })
        })
        .collect();
    let open = || async {
        let text = http(server.metrics.unwrap(), "GET", "/metrics", &[], "").await.text();
        text.lines().find_map(|l| l.strip_prefix("beam_event_streams ")).unwrap().parse::<usize>().unwrap()
    };
    while open().await < LISTENERS {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let before = store.names.load(SeqCst);
    let busy = server.app.api.work.clone().acquire_many_owned(WORKERS as u32).await.unwrap();
    rename().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(store.names.load(SeqCst), before, "read beside the workers");
    drop(busy);
    for stream in streams {
        let text = tokio::time::timeout(Duration::from_secs(10), stream).await.unwrap().unwrap();
        assert_eq!(text.matches("event: transaction").count(), 1, "{text}");
    }
    assert_eq!(store.names.load(SeqCst) - before, 1);
    server.stop().await;
}
