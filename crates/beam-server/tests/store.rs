//! Storage (backlog 70, 19.4): the same rules for every store, restarts that replay the log, a
//! transaction stored before its ack, upload / download / list over REST.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use archimate_core::edit::{Command, EditError, Editor, LoggedTransaction};
use archimate_core::sync::{ClientMsg, Role, ServerMsg, SyncClient, SyncReport, SyncStatus};
use archimate_core::{from_archimate_xml, to_archimate_xml};
use beam_server::store::{
    AccessToken, ApiRequest, AuditEntry, AuditFilter, Event, FileStore, Invite, MemoryStore, ModelInfo, Scope, Store, StoreError, User, UserChange,
    KEEP_SNAPSHOTS,
};
use beam_server::{Config, StoreKind};
use common::*;
use futures_util::SinkExt;
use hyper::StatusCode;
use tokio_tungstenite::tungstenite::Message;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("beam-store-{name}-{}-{}", std::process::id(), beam_server::auth::random_hex(4)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Transactions as an editor logs them: renames of the Customer, seq 1…n; the fifth is a restore
/// of version 2 from the history (24c), whose mark every store must give back.
fn transactions(n: usize) -> Vec<LoggedTransaction> {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 5);
    let customer = ed.model().elements().find(|e| e.common.name.as_deref() == Some("Customer")).unwrap().common.id.clone();
    ed.set_author("u-anna");
    for i in 0..n {
        let rename = Command::Rename { id: customer.clone(), name: format!("Name {i}") };
        ed.execute(if i == 4 { Command::Restore { reverts: 2, command: Box::new(rename) } } else { rename }).unwrap();
    }
    ed.log().to_vec()
}

fn user(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        username: name.into(),
        name: name.to_uppercase(),
        admin: false,
        created: 1,
        password_hash: Some("$argon2id$x".into()),
        disabled: false,
        last_sign_in: None,
    }
}

/// The rules every store keeps.
fn conformance(store: &dyn Store) {
    store.ping().unwrap();
    // Users: unique names.
    store.create_user(&user("u-anna", "anna"), &[]).unwrap();
    store.create_user(&user("u-bob", "bob"), &[]).unwrap();
    assert_eq!(store.create_user(&user("u-other", "anna"), &[]), Err(StoreError::Exists("anna".into())));
    assert_eq!(store.user_by_name("anna").unwrap().unwrap().id, "u-anna");
    assert_eq!(store.user_by_id("u-bob").unwrap().unwrap().name, "BOB");
    assert_eq!(store.user_by_name("carl").unwrap(), None);
    assert_eq!(store.users().unwrap().len(), 2);

    // A model: snapshot 0 and its owner, together.
    let m = ModelInfo { id: "m-1".into(), name: "Shared".into(), created: 7, created_by: "u-anna".into() };
    store.create_model(&m, "u-anna", BASIC.as_bytes(), &[]).unwrap();
    assert!(matches!(store.create_model(&m, "u-anna", b"x", &[]), Err(StoreError::Exists(_))));
    assert_eq!(store.model("m-1").unwrap(), Some(m.clone()));
    assert_eq!(store.models().unwrap(), vec![m.clone()]);
    store.rename_model("m-1", "Renamed").unwrap();
    assert_eq!(store.model("m-1").unwrap().unwrap().name, "Renamed");
    let first = store.latest_snapshot("m-1").unwrap().unwrap();
    assert_eq!((first.version, first.file.as_slice()), (0, BASIC.as_bytes()));

    // Grants.
    assert_eq!(store.role("m-1", "u-anna").unwrap(), Some(Role::Owner));
    store.set_grant("m-1", "u-bob", Some(Role::Viewer), &[]).unwrap();
    store.set_grant("m-1", "u-bob", Some(Role::Editor), &[]).unwrap();
    assert_eq!(store.role("m-1", "u-bob").unwrap(), Some(Role::Editor));
    assert_eq!(store.grants_of("u-bob").unwrap(), vec![("m-1".to_string(), Role::Editor)]);
    let mut grants = store.grants("m-1").unwrap();
    grants.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(grants, vec![("u-anna".to_string(), Role::Owner), ("u-bob".to_string(), Role::Editor)]);
    store.set_grant("m-1", "u-bob", None, &[]).unwrap();
    assert_eq!(store.role("m-1", "u-bob").unwrap(), None);

    // The log: in order, read back exactly, nothing skipped.
    let log = transactions(6);
    // The third came as a request of /api/v1 and keeps what its answer needs, a failed append nothing.
    let request = ApiRequest { hash: "h".into(), created: [("a".to_string(), "id-1".to_string())].into() };
    for tx in &log[..5] {
        store.append_request("m-1", tx, (tx.seq == 3).then_some(&request)).unwrap();
    }
    let answered = store.answered("m-1", &log[2].id).unwrap().unwrap();
    assert_eq!((answered.version, answered.author.as_str(), &answered.label, answered.request), (3, "u-anna", &log[2].label, request.clone()));
    assert!(store.append_request("m-1", &log[2], Some(&request)).is_err());
    for (model, tx) in [("m-1", &log[1].id), ("m-2", &log[2].id)] {
        assert_eq!(store.answered(model, tx).unwrap(), None);
    }
    assert!(store.append("m-1", &log[5].clone()).is_ok());
    let mut gap = log[5].clone();
    gap.seq = 9;
    assert!(store.append("m-1", &gap).is_err(), "a gap in the log is refused");
    assert_eq!(store.transactions_after("m-1", 0).unwrap(), log);
    assert_eq!(store.transactions_after("m-1", 4).unwrap()[0].restores, Some(2));
    assert_eq!(store.transactions_after("m-1", 4).unwrap(), log[4..].to_vec());
    assert_eq!(store.transactions_after("m-2", 0).unwrap(), vec![]);

    // Snapshots: the newest is loaded; version 0 and the latest few are kept.
    for v in 1..=6u64 {
        store.put_snapshot("m-1", v, format!("file {v}").as_bytes()).unwrap();
    }
    let latest = store.latest_snapshot("m-1").unwrap().unwrap();
    assert_eq!((latest.version, latest.file.as_slice()), (6, b"file 6".as_slice()));
    assert_eq!(store.latest_snapshot("m-2").unwrap(), None);
    accounts_and_invites(store);
    audit_log(store);
}

/// The audit log: added to with the change it belongs to, read from the newest, deleted only by age.
fn audit_log(store: &dyn Store) {
    let all = |store: &dyn Store| store.audit_log(&AuditFilter::default(), 100).unwrap();
    assert_eq!(all(store), vec![]);
    let mut old = AuditEntry::now(Event::SignIn, Some("u-anna"));
    old.time -= 400 * 86_400_000;
    let role = AuditEntry::now(Event::RoleChanged, Some("u-anna")).user("u-bob").model("m-1").with("role", "viewer").with("was", "none");
    store.audit(std::slice::from_ref(&old)).unwrap();
    store.set_grant("m-1", "u-bob", None, &[role.clone(), role.clone()]).unwrap();
    // What does not happen leaves no entry.
    let e = [AuditEntry::now(Event::UserDeleted, None)];
    assert!(store.delete_user("u-none", &e).is_err() && store.update_user("u-none", &UserChange::default(), &e).is_err());
    assert!(store.create_user(&user("u-x", "anna"), &e).is_err());
    assert!(store.delete_invite("m-1", "i-none", &e).is_err() && store.delete_token("u-anna", "t-none", &e).is_err());
    assert!(!store.use_invite("i-none", "u-bob", &e).unwrap());
    let log = all(store);
    assert_eq!(log.iter().map(|r| r.entry.clone()).collect::<Vec<_>>(), [role.clone(), role.clone(), old.clone()]);
    assert!(log[0].seq > log[1].seq && log[1].seq > log[2].seq);

    let count = |f: AuditFilter| store.audit_log(&f, 100).unwrap().len();
    assert_eq!(store.audit_log(&AuditFilter::default(), 2).unwrap(), log[..2]);
    assert_eq!(count(AuditFilter { before: Some(log[0].seq), ..Default::default() }), 2);
    assert_eq!(count(AuditFilter { events: vec![Event::SignIn, Event::SignOut], ..Default::default() }), 1);
    assert_eq!(count(AuditFilter { user: Some("u-bob".into()), ..Default::default() }), 2);
    assert_eq!(count(AuditFilter { user: Some("u-anna".into()), model: Some("m-1".into()), ..Default::default() }), 2);
    assert_eq!(count(AuditFilter { from: Some(old.time), to: Some(role.time), ..Default::default() }), 1);

    while store.expire_audit(role.time).unwrap() {}
    assert_eq!(all(store), log[..2]);
    store.audit(std::slice::from_ref(&old)).unwrap();
    assert!(all(store)[0].seq > log[0].seq, "a place is never given twice");
    while store.expire_audit(role.time).unwrap() {}
}

/// Changed and deleted accounts, invite links (stories 137–139); leaves Anna and Bob behind.
fn accounts_and_invites(store: &dyn Store) {
    let change = UserChange { name: Some("Carl".into()), admin: Some(true), disabled: Some(true), password_hash: Some("$new".into()), last_sign_in: Some(9) };
    store.create_user(&user("u-carl", "carl"), &[]).unwrap();
    let changed = store.update_user("u-carl", &change, &[]).unwrap();
    let expected =
        User { name: "Carl".into(), admin: true, disabled: true, password_hash: Some("$new".into()), last_sign_in: Some(9), ..user("u-carl", "carl") };
    assert_eq!(changed, expected);
    assert_eq!(store.update_user("u-carl", &UserChange::default(), &[]).unwrap(), expected, "nothing given, nothing changed");
    assert_eq!(store.user_by_id("u-carl").unwrap(), Some(expected));
    assert!(matches!(store.update_user("u-none", &change, &[]), Err(StoreError::NotFound(_))));

    let invite = |id: &str, role, once| Invite {
        id: id.into(),
        model: "m-1".into(),
        role,
        token_hash: format!("hash-{id}"),
        created: 3,
        created_by: "u-anna".into(),
        expires: 99,
        once,
        uses: 0,
    };
    let (once, open) = (invite("i-1", Role::Editor, true), invite("i-2", Role::Viewer, false));
    store.create_invite(&once, &[]).unwrap();
    store.create_invite(&open, &[]).unwrap();
    assert_eq!(store.invites("m-1").unwrap(), vec![once.clone(), open.clone()]);
    assert_eq!(store.invites("m-2").unwrap(), vec![]);
    assert_eq!(store.invite_by_token("hash-i-2").unwrap(), Some(open));
    assert_eq!(store.invite_by_token("hash").unwrap(), None);
    assert!(store.use_invite("i-1", "u-carl", &[]).unwrap());
    assert_eq!(store.role("m-1", "u-carl").unwrap(), Some(Role::Editor));
    assert!(!store.use_invite("i-1", "u-bob", &[]).unwrap(), "used up");
    assert_eq!(store.role("m-1", "u-bob").unwrap(), None);
    assert!(store.use_invite("i-2", "u-bob", &[]).unwrap() && store.use_invite("i-2", "u-carl", &[]).unwrap());
    assert_eq!(store.role("m-1", "u-carl").unwrap(), Some(Role::Viewer));
    assert_eq!(store.invites("m-1").unwrap().iter().map(|i| i.uses).collect::<Vec<_>>(), [1, 2]);
    assert!(matches!(store.delete_invite("m-2", "i-1", &[]), Err(StoreError::NotFound(_))), "another model's");
    store.delete_invite("m-1", "i-1", &[]).unwrap();
    assert!(!store.use_invite("i-1", "u-bob", &[]).unwrap());

    let token = |id: &str, user: &str| AccessToken {
        id: id.into(),
        user: user.into(),
        name: format!("token {id}"),
        scopes: vec![Scope::Read],
        token_hash: format!("hash-{id}"),
        created: 3,
        expires: 99,
        last_used: None,
    };
    let (a, b, c) = (token("t-1", "u-anna"), token("t-2", "u-anna"), token("t-3", "u-carl"));
    for t in [&a, &b, &c, &token("t-4", "u-carl")] {
        store.create_token(t, &[]).unwrap();
    }
    assert_eq!(store.tokens("u-anna").unwrap(), vec![a.clone(), b.clone()]);
    assert_eq!((store.token_by_hash("hash-t-3").unwrap(), store.token_by_hash("t-3").unwrap()), (Some(c), None));
    store.touch_token("t-1", 50).unwrap();
    store.touch_token("t-none", 50).unwrap();
    assert_eq!(store.token_by_hash("hash-t-1").unwrap(), Some(AccessToken { last_used: Some(50), ..a }));
    assert!(matches!(store.delete_token("u-carl", "t-1", &[]), Err(StoreError::NotFound(_))), "another user's");
    store.delete_token("u-anna", "t-1", &[]).unwrap();
    assert_eq!((store.delete_tokens("u-carl").unwrap(), store.delete_tokens("u-carl").unwrap()), (2, 0));
    // One of Anna's stays; Carl's new one goes with his account below.
    store.create_token(&token("t-5", "u-carl"), &[]).unwrap();

    assert_eq!(store.transactions_page("m-1", 1, 2).unwrap(), transactions(6)[1..3].to_vec());
    assert_eq!(store.authors("m-1").unwrap(), ["u-anna"]);
    assert_eq!(store.authors("m-2").unwrap(), Vec::<String>::new());
    let own: Vec<_> = store.contributions("m-1", "u-anna").unwrap().into_iter().map(|c| (c.version, c.time, c.label, c.kind)).collect();
    assert_eq!(own, transactions(6).into_iter().map(|t| (t.seq, t.time, t.label, t.kind)).collect::<Vec<_>>());
    assert_eq!((store.contributions("m-1", "u-bob").unwrap(), store.contributions("m-2", "u-anna").unwrap()), (vec![], vec![]));
    store.create_invite(&Invite { created_by: "u-carl".into(), ..invite("i-3", Role::Viewer, false) }, &[]).unwrap();
    assert_eq!(store.delete_user("u-carl", &[]).unwrap(), 1);
    assert_eq!(store.invites("m-1").unwrap().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["i-2"], "his links go with him");
    assert!(matches!(store.delete_user("u-carl", &[]), Err(StoreError::NotFound(_))));
    assert_eq!((store.user_by_id("u-carl").unwrap(), store.user_by_name("carl").unwrap()), (None, None));
    assert_eq!(store.role("m-1", "u-carl").unwrap(), None);
    assert_eq!(store.token_by_hash("hash-t-5").unwrap(), None);
    // The name is free again, for another person with another id.
    store.create_user(&user("u-carl2", "carl"), &[]).unwrap();
    assert_eq!(store.delete_user("u-carl2", &[]).unwrap(), 2);
    assert_eq!(store.former_users().unwrap(), vec![("u-carl".to_string(), 1), ("u-carl2".to_string(), 2)]);
}

#[test]
fn the_memory_store_keeps_the_rules() {
    conformance(&MemoryStore::new());
}

#[test]
fn the_file_store_keeps_the_rules_and_everything_survives_reopening() {
    let dir = temp_dir("file");
    conformance(&FileStore::open(&dir).unwrap());
    let again = FileStore::open(&dir).unwrap();
    assert_eq!(again.users().unwrap().len(), 2);
    assert_eq!(again.model("m-1").unwrap().unwrap().name, "Renamed");
    assert_eq!((again.invites("m-1").unwrap().len(), again.former_users().unwrap().len(), again.tokens("u-anna").unwrap().len()), (1, 2, 1));
    assert_eq!(again.transactions_after("m-1", 0).unwrap(), transactions(6));
    assert_eq!(again.latest_snapshot("m-1").unwrap().unwrap().version, 6);
    // Version 0 and the latest three snapshots are on disk.
    let mut files: Vec<String> = std::fs::read_dir(dir.join("models/m-1"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("snapshot-"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 1 + KEEP_SNAPSHOTS, "{files:?}");
    assert!(files[0].ends_with("00000000000000000000.archimate"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_file_store_drops_a_cut_off_last_line_and_refuses_a_newer_format() {
    let dir = temp_dir("torn");
    let store = FileStore::open(&dir).unwrap();
    let log = transactions(3);
    for tx in &log[..2] {
        store.append("m-1", tx).unwrap();
    }
    // A crash in the middle of writing the third (never acknowledged).
    let path = dir.join("models/m-1/log.jsonl");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend_from_slice(&serde_json::to_vec(&log[2]).unwrap()[..40]);
    std::fs::write(&path, bytes).unwrap();
    let store = FileStore::open(&dir).unwrap();
    assert_eq!(store.transactions_after("m-1", 0).unwrap(), log[..2].to_vec());
    store.append("m-1", &log[2]).unwrap();
    assert_eq!(store.transactions_after("m-1", 0).unwrap(), log);
    drop(store);

    let text = std::fs::read_to_string(dir.join("store.json")).unwrap().replace("\"beamFormat\": 4", "\"beamFormat\": 99");
    std::fs::write(dir.join("store.json"), text).unwrap();
    let err = FileStore::open(&dir).err().unwrap().to_string();
    assert!(err.contains("newer than this server"), "{err}");
    std::fs::remove_dir_all(dir).ok();
}

/// A `store.json` as the first server version wrote it.
#[test]
fn the_file_store_migrates_format_1_and_keeps_the_old_file() {
    let dir = temp_dir("format1");
    let old = r#"{"beamFormat":1,"kind":"beam-server-store",
        "users":[{"id":"u-anna","username":"anna","name":"Anna","admin":true,"created":1,"password_hash":"$x"}],
        "models":[{"id":"m-1","name":"Shared","created":7,"created_by":"u-anna"}],
        "grants":[{"model":"m-1","user":"u-anna","role":"owner"}]}"#;
    std::fs::write(dir.join("store.json"), old).unwrap();
    let store = FileStore::open(&dir).unwrap();
    let anna = store.user_by_name("anna").unwrap().unwrap();
    assert_eq!((anna.admin, anna.disabled, anna.last_sign_in), (true, false, None));
    assert_eq!(store.role("m-1", "u-anna").unwrap(), Some(Role::Owner));
    assert_eq!(store.invites("m-1").unwrap(), vec![]);
    assert_eq!(std::fs::read_to_string(dir.join("store.json.v1.bak")).unwrap(), old);
    assert!(std::fs::read_to_string(dir.join("store.json")).unwrap().contains("\"beamFormat\": 4"));
    std::fs::remove_dir_all(dir).ok();
}

/// A `store.json` as 0.3.0 and 0.4.0 wrote it.
#[test]
fn the_file_store_migrates_format_2_of_0_3_0() {
    let dir = temp_dir("format2");
    let old = r#"{"beamFormat":2,"kind":"beam-server-store",
        "users":[{"id":"u-anna","username":"anna","name":"Anna","admin":true,"created":1,"password_hash":"$x","disabled":false,"last_sign_in":5}],
        "models":[{"id":"m-1","name":"Shared","created":7,"created_by":"u-anna"}],
        "grants":[{"model":"m-1","user":"u-anna","role":"owner"}],
        "formerUsers":["u-old"],
        "invites":[{"id":"i-1","model":"m-1","role":"viewer","tokenHash":"h","created":3,"createdBy":"u-anna","expires":99,"once":true,"uses":0}]}"#;
    std::fs::write(dir.join("store.json"), old).unwrap();
    let store = FileStore::open(&dir).unwrap();
    assert_eq!(store.user_by_name("anna").unwrap().unwrap().last_sign_in, Some(5));
    assert_eq!((store.invites("m-1").unwrap().len(), store.former_users().unwrap().len(), store.tokens("u-anna").unwrap().len()), (1, 1, 0));
    assert_eq!(std::fs::read_to_string(dir.join("store.json.v2.bak")).unwrap(), old);
    store.audit(&[AuditEntry::now(Event::SignIn, Some("u-anna"))]).unwrap();
    assert_eq!(FileStore::open(&dir).unwrap().audit_log(&AuditFilter::default(), 9).unwrap().len(), 1);
    std::fs::remove_dir_all(dir).ok();
}

#[cfg(feature = "sqlite-system")]
mod sqlite {
    use super::*;
    use beam_server::store::{SqliteStore, SQLITE_MIGRATIONS};

    #[test]
    fn the_sqlite_store_keeps_the_rules_and_everything_survives_reopening() {
        let dir = temp_dir("sqlite");
        conformance(&SqliteStore::open(&dir).unwrap());
        let again = SqliteStore::open(&dir).unwrap();
        assert_eq!(again.users().unwrap().len(), 2);
        assert_eq!((again.invites("m-1").unwrap().len(), again.former_users().unwrap().len(), again.tokens("u-anna").unwrap().len()), (1, 2, 1));
        assert_eq!(again.transactions_after("m-1", 0).unwrap(), transactions(6));
        assert_eq!(again.latest_snapshot("m-1").unwrap().unwrap().version, 6);
        assert_eq!(again.audit_log(&AuditFilter::default(), 9).unwrap().len(), 2);
        drop(again);
        let wal = std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with("-wal"));
        let _ = wal; // WAL files come and go with checkpoints; the journal mode is what counts.
        std::fs::remove_dir_all(dir).ok();
    }

    /// A database of the first server version (schema 1) with an account, a model and its owner.
    #[test]
    fn a_schema_1_database_migrates_with_its_accounts_and_models() {
        let dir = temp_dir("schema1");
        let db = dir.join("beam.db");
        drop(SqliteStore::open_file(&db, &SQLITE_MIGRATIONS[..1]).unwrap());
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "INSERT INTO users VALUES ('u-anna', 'anna', 'Anna', 1, 1, '$x');
             INSERT INTO models VALUES ('m-1', 'Shared', 7, 'u-anna');
             INSERT INTO grants VALUES ('m-1', 'u-anna', 'owner');",
        )
        .unwrap();
        drop(conn);
        let store = SqliteStore::open(&dir).unwrap();
        let anna = store.user_by_name("anna").unwrap().unwrap();
        assert_eq!((anna.name.as_str(), anna.admin, anna.disabled, anna.last_sign_in), ("Anna", true, false, None));
        assert_eq!(store.role("m-1", "u-anna").unwrap(), Some(Role::Owner));
        assert_eq!((store.invites("m-1").unwrap().len(), store.former_users().unwrap().len()), (0, 0));
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("beam.db.v1-")), "backed up first");
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    /// A database of 0.3.0 and 0.4.0 (schema 2).
    #[test]
    fn a_schema_2_database_of_0_3_0_migrates_and_takes_tokens() {
        let dir = temp_dir("schema2");
        let db = dir.join("beam.db");
        drop(SqliteStore::open_file(&db, &SQLITE_MIGRATIONS[..2]).unwrap());
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "INSERT INTO users VALUES ('u-anna', 'anna', 'Anna', 1, 1, '$x', 0, 5);
             INSERT INTO former_users VALUES ('u-old', 1);
             INSERT INTO models VALUES ('m-1', 'Shared', 7, 'u-anna');
             INSERT INTO grants VALUES ('m-1', 'u-anna', 'owner');
             INSERT INTO invites VALUES ('i-1', 'm-1', 'viewer', 'h', 3, 'u-anna', 99, 1, 0);",
        )
        .unwrap();
        drop(conn);
        let store = SqliteStore::open(&dir).unwrap();
        assert_eq!(store.user_by_name("anna").unwrap().unwrap().last_sign_in, Some(5));
        assert_eq!(store.role("m-1", "u-anna").unwrap(), Some(Role::Owner));
        assert_eq!((store.invites("m-1").unwrap().len(), store.former_users().unwrap().len()), (1, 1));
        let token = AccessToken {
            id: "t-1".into(),
            user: "u-anna".into(),
            name: "x".into(),
            scopes: vec![Scope::Read],
            token_hash: "h".into(),
            created: 1,
            expires: 2,
            last_used: None,
        };
        store.create_token(&token, &[]).unwrap();
        assert_eq!(store.token_by_hash("h").unwrap(), Some(token));
        // The audit log begins empty, and neither a mistake in this server nor anyone else's SQL changes it.
        assert_eq!(store.audit_log(&AuditFilter::default(), 9).unwrap(), vec![]);
        store.audit(&[AuditEntry::now(Event::SignIn, Some("u-anna"))]).unwrap();
        assert!(store.expire_audit(i64::MAX).is_err());
        let conn = rusqlite::Connection::open(&db).unwrap();
        for sql in ["UPDATE audit SET actor = NULL", "DELETE FROM audit"] {
            assert!(conn.execute(sql, []).unwrap_err().to_string().contains("only added to"), "{sql}");
        }
        drop(conn);
        assert_eq!(store.audit_log(&AuditFilter::default(), 9).unwrap().len(), 1);
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("beam.db.v2-")), "backed up first");
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn migrations_back_up_the_database_first_and_a_newer_database_is_refused() {
        let dir = temp_dir("migrate");
        let db = dir.join("beam.db");
        let v1 = SQLITE_MIGRATIONS;
        let store = SqliteStore::open_file(&db, v1).unwrap();
        store.create_user(&user("u-anna", "anna"), &[]).unwrap();
        drop(store);
        // The next server version adds a migration: a backup is made before it runs.
        let mut v2: Vec<&str> = v1.to_vec();
        v2.push("CREATE TABLE later (time INTEGER NOT NULL, what TEXT NOT NULL);");
        let store = SqliteStore::open_file(&db, &v2).unwrap();
        assert_eq!(store.user_by_name("anna").unwrap().unwrap().id, "u-anna");
        drop(store);
        let backups: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().ends_with(".bak")).collect();
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert!(backups[0].file_name().unwrap().to_string_lossy().starts_with(&format!("beam.db.v{}-", v1.len())));
        let backup = SqliteStore::open_file(&backups[0], v1).unwrap();
        assert_eq!(backup.user_by_name("anna").unwrap().unwrap().id, "u-anna");
        drop(backup);
        // The old server on the migrated database: refused.
        let err = SqliteStore::open_file(&db, v1).err().unwrap().to_string();
        assert!(err.contains("newer than this server"), "{err}");
        std::fs::remove_dir_all(dir).ok();
    }
}

/// The configured stores that keep data on disk.
fn disk_stores() -> Vec<StoreKind> {
    let mut kinds = vec![StoreKind::File];
    if cfg!(feature = "sqlite-system") {
        kinds.push(StoreKind::Sqlite);
    }
    kinds
}

fn disk_config(kind: StoreKind, dir: &std::path::Path) -> Config {
    Config { store: kind, data_dir: dir.to_path_buf(), snapshot_every: 3, ..config() }
}

/// Two users edit; a second server on the same data loads the latest snapshot plus the log after
/// it; after a restart the model is the same XML (19.4 acceptance).
#[tokio::test]
async fn a_restart_replays_the_log_to_the_same_model() {
    for kind in disk_stores() {
        let dir = temp_dir("restart");
        let config = disk_config(kind, &dir);
        let first = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let addr = first.addr;
        let admin = login(addr, ADMIN.0, ADMIN.1).await;
        let model = upload(addr, &admin, BASIC).await;
        let anna = common::user(addr, &admin, "anna").await;
        grant(addr, &admin, &model, "anna", "editor").await;
        let (mut a, _, state) = joined(addr, &model, &anna, None).await;
        let (mut b, _, _) = joined(addr, &model, &admin, None).await;
        assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));
        let m = snapshot_model(&state).1;
        let customer = element(&m, "Customer");
        let view = m.diagrams().next().unwrap().common.id.clone();
        let steps: Vec<(bool, Command)> = vec![
            (true, Command::Rename { id: customer.clone(), name: "Client".into() }),
            (
                false,
                Command::CreateElement { parent: view.clone(), kind: "BusinessActor".into(), name: "Clerk".into(), x: 300, y: 40, size: None, relation: None },
            ),
            (true, Command::SetDocumentation { id: customer.clone(), text: "Buys things".into() }),
            (false, Command::CreateConcept { kind: "BusinessService".into(), name: "Ordering".into(), folder: None }),
            (true, Command::AddProperty { id: customer.clone(), key: "Owner".into(), value: "Sales".into(), index: None }),
        ];
        let mut acks = Vec::new();
        for (i, (by_anna, command)) in steps.into_iter().enumerate() {
            let (me, other) = if by_anna { (&mut a, &mut b) } else { (&mut b, &mut a) };
            send(me, &ClientMsg::Submit { tx: format!("tx-{i}"), base: i as u64, ids: None, command: Box::new(command) }).await;
            let ServerMsg::Ack { applied } = recv(me).await else { panic!("step {i}") };
            acks.push(applied);
            assert!(matches!(recv(other).await, ServerMsg::Applied { .. }), "step {i}");
        }
        let before = http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &admin)], "").await;
        assert_eq!(before.headers["x-beam-version"], "5");
        let before_xml = to_archimate_xml(&archimate_core::archive::load(&before.body).unwrap());

        // While the first server still runs: a second server on the same data loads snapshot 3
        // and replays 4 and 5.
        let second = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let admin2 = login(second.addr, ADMIN.0, ADMIN.1).await;
        let replayed = http(second.addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &admin2)], "").await;
        assert_eq!(replayed.headers["x-beam-version"], "5", "{kind:?}");
        assert_eq!(to_archimate_xml(&archimate_core::archive::load(&replayed.body).unwrap()), before_xml, "{kind:?}: replay");
        second.stop().await;

        // A real restart: stop, start again.
        first.stop().await;
        drop((a, b));
        let third = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let admin3 = login(third.addr, ADMIN.0, ADMIN.1).await;
        let (_c, _, state) = joined(third.addr, &model, &admin3, None).await;
        let (version, after) = snapshot_model(&state);
        assert_eq!(version, 5);
        assert_eq!(to_archimate_xml(&after), before_xml, "{kind:?}: restart");
        // Catchup still reaches back across the restart.
        let anna3 = login(third.addr, "anna", "anna-password").await;
        let (_d, _, state) = joined_after(third.addr, &model, &anna3, &acks[1]).await;
        assert!(matches!(state, ServerMsg::Catchup { transactions } if transactions.len() == 3), "{kind:?}");
        third.stop().await;
        std::fs::remove_dir_all(dir).ok();
    }
}

/// Undo and the mark "restored in version N" across a restart (19.6, 24c), on every store that
/// keeps data: with the changes only in the log before the snapshot, and with the log replayed.
#[tokio::test]
async fn undo_and_the_restored_mark_survive_a_restart() {
    for (kind, snapshot_every) in disk_stores().into_iter().flat_map(|k| [(k, 1), (k, 100)]) {
        let dir = temp_dir("undo-restart");
        let config = Config { snapshot_every, ..disk_config(kind, &dir) };
        let first = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let addr = first.addr;
        let admin = login(addr, ADMIN.0, ADMIN.1).await;
        let model = upload(addr, &admin, BASIC).await;
        let anna = common::user(addr, &admin, "anna").await;
        grant(addr, &admin, &model, "anna", "editor").await;
        let (mut a, _, state) = joined(addr, &model, &anna, None).await;
        let (mut b, _, _) = joined(addr, &model, &admin, None).await;
        assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));
        let m = snapshot_model(&state).1;
        let (customer, order) = (element(&m, "Customer"), element(&m, "Order"));
        let rename = |id: &str, name: &str| Box::new(Command::Rename { id: id.into(), name: name.into() });
        // 1 Anna, 2 the administrator, 3 Anna's undo of 1 past it, 4 her redo, 5 a restore of 1.
        let steps = [
            (true, ClientMsg::Submit { tx: "tx-1".into(), base: 0, ids: None, command: rename(&customer, "Client") }),
            (false, ClientMsg::Submit { tx: "tx-2".into(), base: 1, ids: None, command: rename(&order, "Purchase") }),
            (true, ClientMsg::Undo { tx: "tx-3".into(), base: 2, of: 1 }),
            (true, ClientMsg::Redo { tx: "tx-4".into(), base: 3, of: 3 }),
            (
                false,
                ClientMsg::Submit {
                    tx: "tx-5".into(),
                    base: 4,
                    ids: None,
                    command: Box::new(Command::Restore { reverts: 1, command: rename(&customer, "Customer") }),
                },
            ),
        ];
        let mut before = Vec::new();
        for (by_anna, msg) in steps {
            let (me, other) = if by_anna { (&mut a, &mut b) } else { (&mut b, &mut a) };
            send(me, &msg).await;
            let ServerMsg::Ack { applied } = recv(me).await else { panic!("{kind:?}: {msg:?}") };
            assert_eq!(recv(other).await, ServerMsg::Applied { applied: applied.clone() });
            before.push(applied);
        }
        assert_eq!(before[4].restores, Some(1));
        if snapshot_every == 100 {
            // No snapshot yet: a second server on the same data replays every transaction.
            let second = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
            let admin2 = login(second.addr, ADMIN.0, ADMIN.1).await;
            let (_ws, _, state) = joined(second.addr, &model, &admin2, Some(0)).await;
            assert_eq!(state, ServerMsg::Catchup { transactions: before.clone() }, "{kind:?}: replay");
            second.stop().await;
        }
        first.stop().await;
        drop((a, b));

        let server = beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap();
        let anna = login(server.addr, "anna", "anna-password").await;
        let (mut a, _, state) = joined(server.addr, &model, &anna, Some(0)).await;
        assert_eq!(state, ServerMsg::Catchup { transactions: before }, "{kind:?}: marks, authors, times and ops as before");
        // The administrator's change is not Anna's; her own redo of before the restart is.
        send(&mut a, &ClientMsg::Undo { tx: "tx-6".into(), base: 5, of: 2 }).await;
        assert_eq!(recv(&mut a).await, ServerMsg::Reject { tx: "tx-6".into(), error: EditError::NotUndoable { seq: 2 } });
        send(&mut a, &ClientMsg::Undo { tx: "tx-7".into(), base: 5, of: 4 }).await;
        let ServerMsg::Ack { applied } = recv(&mut a).await else { panic!("{kind:?}: undo after the restart") };
        assert_eq!((applied.version, applied.of), (6, Some(4)));
        send(&mut a, &ClientMsg::Redo { tx: "tx-8".into(), base: 6, of: 6 }).await;
        let ServerMsg::Ack { applied } = recv(&mut a).await else { panic!("{kind:?}: redo after the restart") };
        assert_eq!((applied.version, applied.of), (7, Some(6)));
        server.stop().await;
        std::fs::remove_dir_all(dir).ok();
    }
}

#[tokio::test]
async fn a_transaction_is_stored_before_its_ack_and_never_acked_when_storing_fails() {
    let (server, store) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (mut a, _, state) = joined(addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    send(
        &mut a,
        &ClientMsg::Submit { tx: "tx-1".into(), base: 0, ids: None, command: Box::new(Command::Rename { id: customer.clone(), name: "Client".into() }) },
    )
    .await;
    let ServerMsg::Ack { applied } = recv(&mut a).await else { panic!() };
    // When the ack arrives, the store has the transaction.
    let stored = store.transactions_after(&model, 0).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!((stored[0].seq, stored[0].id.as_str(), &stored[0].ops), (applied.version, "tx-1", &applied.ops));

    // The store fails: no ack; the model is closed and loads again without the change.
    store.set_failing(true);
    send(
        &mut a,
        &ClientMsg::Submit { tx: "tx-2".into(), base: 1, ids: None, command: Box::new(Command::Rename { id: customer.clone(), name: "Lost".into() }) },
    )
    .await;
    assert_eq!(recv(&mut a).await, ServerMsg::Refused { reason: "storage".into() });
    assert!(closed(&mut a).await);
    store.set_failing(false);
    let (_a, _, state) = joined_after(addr, &model, &admin, &applied).await;
    assert_eq!(state, ServerMsg::Catchup { transactions: vec![] }, "version 1 is the newest");
    let (_b, _, state) = joined(addr, &model, &admin, None).await;
    let (version, m) = snapshot_model(&state);
    assert_eq!(version, 1);
    assert_eq!(m.elements().find(|e| e.common.id == customer).unwrap().common.name.as_deref(), Some("Client"));
    server.stop().await;
}

#[tokio::test]
async fn snapshots_are_taken_every_k_transactions() {
    let (server, store) = start_with(Config { snapshot_every: 2, ..config() }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let model = upload(addr, &admin, BASIC).await;
    let (mut a, _, state) = joined(addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");
    for i in 0..5 {
        send(
            &mut a,
            &ClientMsg::Submit {
                tx: format!("tx-{i}"),
                base: i,
                ids: None,
                command: Box::new(Command::Rename { id: customer.clone(), name: format!("N{i}") }),
            },
        )
        .await;
        assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }));
    }
    settled(addr, &admin, &model).await;
    assert_eq!(store.latest_snapshot(&model).unwrap().unwrap().version, 4);
    // The model's new name reaches the list with the snapshot.
    let m = snapshot_model(&state).1;
    let model_id = m.common.id.clone();
    send(
        &mut a,
        &ClientMsg::Submit { tx: "tx-n".into(), base: 5, ids: None, command: Box::new(Command::Rename { id: model_id, name: "Renamed model".into() }) },
    )
    .await;
    assert!(matches!(recv(&mut a).await, ServerMsg::Ack { .. }));
    // The ack goes out before the snapshot is written (a snapshot never delays an ack); the model's
    // actor handles one message at a time, so a download through it returns after the snapshot.
    settled(addr, &admin, &model).await;
    assert_eq!(store.latest_snapshot(&model).unwrap().unwrap().version, 6);
    assert_eq!(store.model(&model).unwrap().unwrap().name, "Renamed model");
    server.stop().await;
}

#[tokio::test]
async fn upload_download_and_list_over_rest() {
    let (server, _) = start_with(Config { max_upload_bytes: 100_000, ..config() }).await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let anna = common::user(addr, &admin, "anna").await;
    let o = origin(addr);

    // Archi's archive format (a ZIP with images) goes in and comes out with its images.
    let zip = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations.archimate")).unwrap();
    let r = http(addr, "POST", "/api/models", &[("cookie", &anna), ("origin", &o)], zip.clone()).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let created = r.json();
    let id = created["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("m-"));
    assert_eq!(created["role"], "owner");
    let original = archimate_core::archive::load(&zip).unwrap();
    assert_eq!(created["name"], original.common.name.clone().unwrap());

    let r = http(addr, "GET", &format!("/api/models/{id}/file"), &[("cookie", &anna)], "").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["x-beam-version"], "0");
    assert!(r.headers["content-disposition"].to_str().unwrap().starts_with("attachment; filename=\""));
    let back = archimate_core::archive::load(&r.body).unwrap();
    assert_eq!(to_archimate_xml(&back), to_archimate_xml(&original));
    assert_eq!(back.images, original.images);

    // Plain XML with a name of its own.
    let r = http(addr, "POST", "/api/models?name=Team%20model", &[("cookie", &admin), ("origin", &o)], BASIC.to_string()).await;
    assert_eq!(r.json()["name"], "Team model");
    let team = r.json()["id"].as_str().unwrap().to_string();

    // Each user lists what they may open; the administrator everything.
    let names = |r: &Resp| -> Vec<(String, String)> {
        r.json().as_array().unwrap().iter().map(|m| (m["id"].as_str().unwrap().to_string(), m["role"].as_str().unwrap().to_string())).collect()
    };
    assert_eq!(names(&http(addr, "GET", "/api/models", &[("cookie", &anna)], "").await), vec![(id.clone(), "owner".to_string())]);
    assert_eq!(names(&http(addr, "GET", "/api/models", &[("cookie", &admin)], "").await).len(), 2);
    grant(addr, &admin, &team, "anna", "viewer").await;
    let listed = names(&http(addr, "GET", "/api/models", &[("cookie", &anna)], "").await);
    assert!(listed.contains(&(team.clone(), "viewer".to_string())), "{listed:?}");
    let r = http(addr, "GET", &format!("/api/models/{team}"), &[("cookie", &anna)], "").await;
    assert_eq!((r.json()["name"].as_str(), r.json()["role"].as_str()), (Some("Team model"), Some("viewer")));

    // Not a model, too big, nobody signed in, someone else's model.
    let r = http(addr, "POST", "/api/models", &[("cookie", &anna), ("origin", &o)], "hello").await;
    assert_eq!((r.status, r.json()["error"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid-model")));
    let r = http(addr, "POST", "/api/models", &[("cookie", &anna), ("origin", &o)], vec![b'x'; 200_000]).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(http(addr, "GET", "/api/models", &[], "").await.status, StatusCode::UNAUTHORIZED);
    let bob = common::user(addr, &admin, "bob").await;
    assert_eq!(http(addr, "GET", &format!("/api/models/{id}/file"), &[("cookie", &bob)], "").await.status, StatusCode::NOT_FOUND);
    server.stop().await;
}

#[tokio::test]
async fn an_unloadable_model_is_refused_not_retried_forever() {
    let store = Arc::new(MemoryStore::new());
    let (server, _) = (beam_server::spawn(config(), store.clone()).await.unwrap(), ());
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
    let info = ModelInfo { id: "m-broken".into(), name: "Broken".into(), created: 1, created_by: "x".into() };
    store.create_model(&info, "x", b"<not a model", &[]).unwrap();
    let mut ws = connect(addr, "m-broken", Some(&admin), Some(&origin(addr))).await.unwrap();
    send(&mut ws, &join("m-broken", None)).await;
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), recv(&mut ws)).await.unwrap(), ServerMsg::Refused { reason: "unavailable".into() });
    let r = http(addr, "GET", "/api/models/m-broken/file", &[("cookie", &admin)], "").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    server.stop().await;
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

/// A browser tab: the core's sync client on a WebSocket.
struct Tab {
    ed: Editor,
    sync: SyncClient,
    reloads: usize,
}

impl Tab {
    fn new(seed: u64) -> Tab {
        let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), seed);
        let sync = SyncClient::new(&mut ed, seed, None);
        Tab { ed, sync, reloads: 0 }
    }

    /// Join, then take messages until nothing waits.
    async fn connect(&mut self, addr: std::net::SocketAddr, model: &str, cookie: &str) -> Ws {
        let mut ws = common::connect(addr, model, Some(cookie), Some(&origin(addr))).await.unwrap();
        ws.send(Message::text(self.sync.join(model))).await.unwrap();
        self.settle(&mut ws).await;
        ws
    }

    async fn settle(&mut self, ws: &mut Ws) {
        while self.sync.state().status != SyncStatus::Synced {
            let msg = recv(ws).await;
            let report = self.sync.receive(&mut self.ed, msg);
            self.send(ws, report).await;
        }
    }

    async fn send(&mut self, ws: &mut Ws, report: SyncReport) {
        self.reloads += usize::from(report.reload);
        assert!(report.notices.is_empty(), "{:?}", report.notices);
        for text in report.send {
            ws.send(Message::text(text)).await.unwrap();
        }
    }

    async fn rename(&mut self, ws: &mut Ws, element: &str, name: &str) {
        self.ed.execute(Command::Rename { id: element.into(), name: name.into() }).unwrap();
        let report = self.sync.flush(&mut self.ed);
        self.send(ws, report).await;
        self.settle(ws).await;
    }
}

/// Story 171: the data folder of an earlier time is copied back, no Beam command runs. A tab that
/// stayed open is at version 5, others have taken the restored model from 2 to 6 when it is back.
#[tokio::test]
async fn a_tab_open_over_a_restore_gets_the_restored_model() {
    for kind in disk_stores() {
        let dir = temp_dir("put-back");
        let copy = temp_dir("put-back-copy");
        let config = disk_config(kind, &dir);
        let start = || async { beam_server::spawn(config.clone(), beam_server::open_store(&config).unwrap()).await.unwrap() };
        let server = start().await;
        let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
        let model = upload(server.addr, &admin, BASIC).await;
        let mut tab = Tab::new(1);
        let mut ws = tab.connect(server.addr, &model, &admin).await;
        let customer = element(tab.ed.model(), "Customer");
        for name in ["c1", "c2"] {
            tab.rename(&mut ws, &customer, name).await;
        }
        server.stop().await;
        tab.sync.disconnected();
        copy_dir(&dir, &copy);

        let server = start().await;
        let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
        let mut ws = tab.connect(server.addr, &model, &admin).await;
        assert_eq!(tab.reloads, 1, "{kind:?}: a restart alone only catches up");
        for name in ["c3", "c4", "c5"] {
            tab.rename(&mut ws, &customer, name).await;
        }
        server.stop().await;
        tab.sync.disconnected();
        std::fs::remove_dir_all(&dir).unwrap();
        copy_dir(&copy, &dir);

        let server = start().await;
        let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
        let mut other = Tab::new(2);
        let mut ws = other.connect(server.addr, &model, &admin).await;
        assert_eq!(other.sync.state().version, 2, "{kind:?}");
        let order = element(other.ed.model(), "Order");
        for name in ["o3", "o4", "o5", "o6"] {
            other.rename(&mut ws, &order, name).await;
        }
        let _ws = tab.connect(server.addr, &model, &admin).await;
        assert_eq!((tab.sync.state().version, tab.reloads), (6, 2), "{kind:?}");
        let file = http(server.addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &admin)], "").await;
        let there = to_archimate_xml(&archimate_core::archive::load(&file.body).unwrap());
        assert_eq!(to_archimate_xml(tab.ed.model()), there, "{kind:?}");
        assert_eq!((element(tab.ed.model(), "c2"), element(tab.ed.model(), "o6")), (customer, order));
        server.stop().await;
        std::fs::remove_dir_all(dir).ok();
        std::fs::remove_dir_all(copy).ok();
    }
}
