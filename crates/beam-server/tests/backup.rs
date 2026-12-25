//! Backup and restore (backlog 72): a copy while people edit, what a failed or damaged backup does,
//! a restore that never costs a newer database, the subcommands of the program.
#![cfg(feature = "sqlite-system")]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use archimate_core::archive;
use archimate_core::edit::{Command, Editor};
use archimate_core::sync::{ClientMsg, ServerMsg};
use beam_server::backup::{self, Manifest};
use beam_server::store::{AuditEntry, AuditFilter, Event, SqliteStore, Store, User, UserChange};
use beam_server::{Config, StoreKind};
use blake2::{Blake2b512, Digest};
use common::*;

/// A folder of its own per test, gone at the end.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("beam-backup-{name}-{}-{}", std::process::id(), beam_server::auth::random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
    fn data(&self) -> PathBuf {
        self.0.join("data")
    }
    fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }
    fn create(&self) -> Result<backup::Made, String> {
        backup::create(&self.data(), &self.backups(), 30, 12)
    }
    /// What is in the backup folder besides the lock, sorted.
    fn listing(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.backups()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.retain(|n| n != ".lock");
        names.sort();
        names
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        username: id.into(),
        name: id.into(),
        admin: true,
        created: 1,
        password_hash: Some("$argon2id$secret".into()),
        disabled: false,
        last_sign_in: None,
    }
}

/// A store with one user and a model per name, each with `changes` changes.
fn store_with(dir: &Path, names: &[&str], changes: usize) -> SqliteStore {
    let store = SqliteStore::open(dir).unwrap();
    store.create_user(&user("u-anna"), &[]).unwrap();
    for (n, name) in names.iter().enumerate() {
        let info = beam_server::store::ModelInfo { id: format!("m-{n}"), name: name.to_string(), created: n as i64, created_by: "u-anna".into() };
        store.create_model(&info, "u-anna", BASIC.as_bytes(), &[]).unwrap();
        change(&store, &info.id, changes);
    }
    store
}

/// `n` more changes of the model `id`: the Customer gets the name "v<version>".
fn change(store: &SqliteStore, id: &str, n: usize) {
    let model = archive::load(BASIC.as_bytes()).unwrap();
    let customer = element(&model, "Customer");
    let from = store.version(id).unwrap() as usize;
    let mut ed = Editor::new(model, 5);
    ed.set_author("u-anna");
    for i in 0..from + n {
        ed.execute(Command::Rename { id: customer.clone(), name: format!("v{}", i + 1) }).unwrap();
    }
    for t in &ed.log()[from..] {
        store.append(id, t).unwrap();
    }
}

fn has(file: &Path, name: &str) -> bool {
    archive::load(&std::fs::read(file).unwrap()).unwrap().elements().any(|e| e.common.name.as_deref() == Some(name))
}

/// Say in the manifest what `path` is now, as someone who covers a change up would.
fn update_manifest(backup: &Path, path: &str) {
    let manifest = backup.join("manifest.json");
    let mut m: Manifest = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    let bytes = std::fs::read(backup.join(path)).unwrap();
    let entry = m.files.iter_mut().find(|f| f.path == path).unwrap();
    entry.size = bytes.len() as u64;
    entry.blake2b = Blake2b512::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(manifest, serde_json::to_vec(&m).unwrap()).unwrap();
}

/// Someone renames without a pause while backups are made: every change is acknowledged, each backup
/// is one state that was there, and a server started from the last one goes on from it.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_server_is_backed_up_while_someone_edits() {
    let t = Temp::new("live");
    let sqlite = |dir: PathBuf| Config { store: StoreKind::Sqlite, data_dir: dir, snapshot_every: 20, submits_per_second: 100_000, ..config() };
    let c = sqlite(t.data());
    let server = beam_server::spawn(c.clone(), beam_server::open_store(&c).unwrap()).await.unwrap();
    let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
    let model = upload(server.addr, &admin, BASIC).await;
    let (mut ws, _, state) = joined(server.addr, &model, &admin, None).await;
    let customer = element(&snapshot_model(&state).1, "Customer");

    let done = Arc::new(AtomicBool::new(false));
    let editing = tokio::spawn({
        let done = done.clone();
        async move {
            let mut n = 0u64;
            while !done.load(Ordering::Relaxed) || n < 30 {
                let command = Command::Rename { id: customer.clone(), name: format!("v{}", n + 1) };
                send(&mut ws, &ClientMsg::Submit { tx: format!("t{n}"), base: n, command: Box::new(command), ids: None }).await;
                match recv(&mut ws).await {
                    ServerMsg::Ack { applied } => assert_eq!(applied.version, n + 1),
                    other => panic!("{other:?}"),
                }
                n += 1;
            }
            n
        }
    });
    let mut versions = Vec::new();
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (data, backups) = (t.data(), t.backups());
        let made = tokio::task::spawn_blocking(move || backup::create(&data, &backups, 30, 12)).await.unwrap().unwrap();
        assert!(made.unreadable.is_empty() && made.deleted.is_empty(), "{made:?}");
        let m = &made.manifest.models[0];
        assert!(m.version > 0 && has(&made.path.join(&m.file), &format!("v{}", m.version)));
        assert_eq!(std::fs::read_to_string(made.path.join(&m.history)).unwrap().lines().count() as u64, m.version);
        versions.push((m.version, made.path));
    }
    done.store(true, Ordering::Relaxed);
    let last = editing.await.unwrap();
    assert!(versions[0].0 < versions[2].0 && versions[2].0 <= last, "{versions:?}, at the end {last}");

    // The disk is lost: restore into a new folder and start there.
    server.stop().await;
    let (version, path) = &versions[2];
    let new = t.0.join("new");
    let restored = backup::restore(path, &new, false, false).unwrap();
    assert!(restored.moved.is_none());
    let c = sqlite(new);
    let server = beam_server::spawn(c.clone(), beam_server::open_store(&c).unwrap()).await.unwrap();
    let admin = login(server.addr, ADMIN.0, ADMIN.1).await;
    let (mut ws, _, state) = joined(server.addr, &model, &admin, None).await;
    let (at, model_now) = snapshot_model(&state);
    assert_eq!(at, *version);
    let id = element(&model_now, &format!("v{version}"));
    send(&mut ws, &ClientMsg::Submit { tx: "after".into(), base: at, command: Box::new(Command::Rename { id, name: "after".into() }), ids: None }).await;
    assert!(matches!(recv(&mut ws).await, ServerMsg::Ack { applied } if applied.version == at + 1));
    server.stop().await;
}

#[test]
fn model_names_stay_names_and_same_names_stay_apart() {
    let t = Temp::new("names");
    let names = ["../../../evil", "CON", "Same", "same", "Same", "C:\\x.", "", "a\nb\u{202e}c", &"long ".repeat(100)];
    drop(store_with(&t.data(), &names, 1));
    let made = t.create().unwrap();
    assert_eq!(made.manifest.models.len(), names.len());
    for (m, name) in made.manifest.models.iter().zip(names) {
        assert_eq!(m.name, name, "the manifest has the real name");
        assert!(has(&made.path.join(&m.file), "v1"));
    }
    assert_eq!(std::fs::read_dir(made.path.join("models")).unwrap().count(), 2 * names.len());
    assert_eq!(std::fs::read_dir(&t.0).unwrap().count(), 2, "nothing outside the backup folder");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&made.path), mode(&made.path.join("beam.db")), mode(&made.path.join(&made.manifest.models[0].file))), (0o700, 0o600, 0o600));
    }
}

#[test]
fn a_failed_backup_leaves_the_good_ones_alone() {
    let t = Temp::new("failed");
    assert!(t.create().unwrap_err().contains("there is no database"));
    drop(store_with(&t.data(), &["One"], 3));
    let good = t.create().unwrap();
    let before = t.listing();
    // The rest of a backup that was cut off is no backup, and the next one clears it away.
    std::fs::create_dir_all(t.backups().join(".partial-beam-20200101T000000Z/models")).unwrap();
    // A damaged page in the middle of the database.
    let db = t.data().join("beam.db");
    let sound = std::fs::read(&db).unwrap();
    let mut bytes = sound.clone();
    let half = bytes.len() / 2;
    for b in &mut bytes[4096..half * 2 - 4096] {
        *b = 0x5a;
    }
    std::fs::write(&db, bytes).unwrap();
    let e = backup::create(&t.data(), &t.backups(), 1, 0).unwrap_err();
    assert!(e.contains("copying the database"), "{e}");
    assert_eq!(t.listing(), before);
    assert!(backup::verify(&good.path).unwrap().problems.is_empty());
    std::fs::write(&db, sound).unwrap();

    // Two at once: the second says so and does nothing.
    let lock = std::fs::File::options().write(true).open(t.backups().join(".lock")).unwrap();
    lock.lock().unwrap();
    assert!(t.create().unwrap_err().contains("another backup"));
    drop(lock);
    t.create().unwrap();
}

#[test]
fn a_model_that_cannot_be_read_costs_neither_the_others_nor_the_old_backups() {
    let t = Temp::new("unreadable");
    drop(store_with(&t.data(), &["Broken", "Fine"], 2));
    let old = t.create().unwrap().path;
    std::fs::rename(&old, t.backups().join("beam-20200101T000000Z")).unwrap();
    let conn = rusqlite::Connection::open(t.data().join("beam.db")).unwrap();
    conn.execute("UPDATE snapshots SET file = 'no model' WHERE model = 'm-0'", []).unwrap();
    drop(conn);
    let made = backup::create(&t.data(), &t.backups(), 1, 0).unwrap();
    assert_eq!((made.unreadable.len(), made.deleted.len()), (1, 0), "{made:?}");
    assert!(made.unreadable[0].contains("Broken"));
    assert!(has(&made.path.join(&made.manifest.models[1].file), "v2"));
    // The rest can be restored.
    assert_eq!(backup::restore(&made.path, &t.0.join("new"), false, false).unwrap().unreadable.len(), 1);
    // Once every model can be read again, old backups go.
    let conn = rusqlite::Connection::open(t.data().join("beam.db")).unwrap();
    conn.execute("UPDATE snapshots SET file = ?1 WHERE model = 'm-0'", [BASIC.as_bytes()]).unwrap();
    drop(conn);
    // A folder that only looks like a backup is not touched, however old.
    std::fs::create_dir(t.backups().join("beam-19990101T000000Z")).unwrap();
    std::fs::create_dir(t.backups().join("notes")).unwrap();
    let made = backup::create(&t.data(), &t.backups(), 1, 0).unwrap();
    assert_eq!(made.deleted, ["beam-20200101T000000Z"]);
    assert!(t.listing().contains(&"beam-19990101T000000Z".to_string()) && t.listing().contains(&"notes".to_string()));
}

#[test]
fn the_check_finds_every_kind_of_damage() {
    let t = Temp::new("check");
    drop(store_with(&t.data(), &["One", "Two"], 3));
    let made = t.create().unwrap();
    let (dir, m) = (&made.path, &made.manifest.models[0]);
    let problems = || backup::verify(dir).unwrap().problems.join("; ");
    assert_eq!(problems(), "");
    // Runs `f` on a file and puts the backup back as it was.
    let with = |path: &str, f: &dyn Fn(&Path)| {
        let (file, manifest) = (dir.join(path), dir.join("manifest.json"));
        let (bytes, before) = (std::fs::read(&file).unwrap(), std::fs::read(&manifest).unwrap());
        f(&file);
        let found = problems();
        std::fs::write(file, bytes).unwrap();
        std::fs::write(manifest, before).unwrap();
        found
    };
    // One bit, anywhere.
    for path in ["beam.db", &m.file, &m.history] {
        let found = with(path, &|p| {
            let mut bytes = std::fs::read(p).unwrap();
            let last = bytes.len() - 20;
            bytes[last] ^= 1;
            std::fs::write(p, bytes).unwrap();
        });
        assert!(found.contains("has changed"), "{path}: {found}");
        assert!(with(path, &|p| std::fs::remove_file(p).unwrap()).contains("is missing"), "{path}");
    }
    std::fs::write(dir.join("models/extra"), "x").unwrap();
    assert!(problems().contains("not in the manifest"));
    std::fs::remove_file(dir.join("models/extra")).unwrap();
    // Hashes that fit do not help when the content does not: another state of the model, a shorter
    // history, a transaction the database has lost.
    let found = with(&m.file, &|p| {
        std::fs::write(p, BASIC).unwrap();
        update_manifest(dir, &m.file);
    });
    assert!(found.contains("another state"), "{found}");
    let found = with(&m.history, &|p| {
        let text = std::fs::read_to_string(p).unwrap();
        std::fs::write(p, text.lines().skip(1).map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        update_manifest(dir, &m.history);
    });
    assert!(found.contains("2 changes in the history"), "{found}");
    let found = with("beam.db", &|p| {
        let conn = rusqlite::Connection::open(p).unwrap();
        conn.execute("DELETE FROM transactions WHERE model = 'm-0' AND version = 3", []).unwrap();
        drop(conn);
        update_manifest(dir, "beam.db");
    });
    assert!(found.contains("version 2 in the database, 3 in the manifest"), "{found}");
    assert_eq!(problems(), "");
    // Half a manifest is no backup.
    std::fs::write(dir.join("manifest.json"), "{\"beamBackup\": 1,").unwrap();
    assert!(backup::verify(dir).is_err());
    assert!(backup::restore(dir, &t.0.join("new"), false, false).is_err());
}

/// The audit log of the database in `dir`, the newest first.
fn events(dir: &Path) -> Vec<Event> {
    SqliteStore::open(dir).unwrap().audit_log(&AuditFilter::default(), 100).unwrap().into_iter().map(|r| r.entry.event).collect()
}

#[test]
fn a_restore_never_costs_a_database() {
    let t = Temp::new("restore");
    let store = store_with(&t.data(), &["One"], 2);
    store.audit(&[AuditEntry::now(Event::SignIn, Some("u-anna"))]).unwrap();
    let made = t.create().unwrap();
    change(&store, "m-0", 3);
    // Somebody has it open, also with --replace.
    for replace in [false, true] {
        let e = backup::restore(&made.path, &t.data(), replace, false).unwrap_err();
        assert!(e.contains("in use"), "{e}");
    }
    drop(store);
    // A server that runs holds the folder, whatever its database looks like.
    let lock = backup::lock_data(&t.data()).unwrap();
    assert!(backup::restore(&made.path, &t.data(), true, false).unwrap_err().contains("another beam-server"));
    drop(lock);
    // Newer: refused, and it says what would be lost.
    let e = backup::restore(&made.path, &t.data(), false, false).unwrap_err();
    assert!(e.contains("\"One\" has 3 later changes") && e.contains("--replace"), "{e}");
    let version = |dir: &Path| SqliteStore::open(dir).unwrap().version("m-0").unwrap();
    assert_eq!(version(&t.data()), 5);
    // A damaged backup replaces nothing.
    let bad = t.0.join("bad");
    std::fs::create_dir_all(bad.join("models")).unwrap();
    for f in made.manifest.files.iter().map(|f| f.path.as_str()).chain(["manifest.json"]) {
        std::fs::copy(made.path.join(f), bad.join(f)).unwrap();
    }
    std::fs::write(bad.join("beam.db"), "cut off").unwrap();
    assert!(backup::restore(&bad, &t.data(), true, false).unwrap_err().contains("not usable"));
    assert_eq!(version(&t.data()), 5);
    // Replaced: the newer one is still there, next to it.
    let restored = backup::restore(&made.path, &t.data(), true, false).unwrap();
    assert_eq!((version(&t.data()), version(&restored.moved.unwrap())), (2, 5));
    // The backup had the audit log, and the restore is in it.
    assert_eq!(restored.not_noted, None);
    let log = events(&t.data());
    assert_eq!(log[..], [Event::BackupRestored, Event::SignIn]);
    // A damaged database can be replaced too.
    std::fs::write(t.data().join("beam.db"), "garbage, not a database at all").unwrap();
    assert!(backup::restore(&made.path, &t.data(), false, false).unwrap_err().contains("cannot be read"));
    backup::restore(&made.path, &t.data(), true, false).unwrap();
    assert_eq!(version(&t.data()), 2);
}

/// Who has an account, and who had one, in the database in `dir`.
fn people(dir: &Path) -> (Vec<String>, Vec<(String, u64)>) {
    let store = SqliteStore::open(dir).unwrap();
    (store.users().unwrap().into_iter().map(|u| u.id).collect(), store.former_users().unwrap())
}

fn former(list: &[(&str, u64)]) -> Vec<(String, u64)> {
    list.iter().map(|(id, n)| (id.to_string(), *n)).collect()
}

#[test]
fn who_was_deleted_after_a_backup_does_not_come_back_with_it() {
    let t = Temp::new("deleted");
    let store = store_with(&t.data(), &["One"], 2);
    for id in ["u-bob", "u-carl", "u-dora"] {
        store.create_user(&user(id), &[]).unwrap();
    }
    store.delete_user("u-bob", &[]).unwrap();
    let old = t.create().unwrap().path;
    // Later: Eve comes and goes, then Carl.
    store.create_user(&user("u-eve"), &[]).unwrap();
    store.delete_user("u-eve", &[]).unwrap();
    store.delete_user("u-carl", &[]).unwrap();
    drop(store);

    // The database that is there knows.
    let restored = backup::restore(&old, &t.data(), true, false).unwrap();
    assert_eq!((restored.deleted_again, restored.deletions_unknown), (former(&[("u-carl", 3)]), None));
    assert_eq!(people(&t.data()), (vec!["u-anna".into(), "u-dora".into()], former(&[("u-bob", 1), ("u-eve", 2), ("u-carl", 3)])));
    assert_eq!(events(&t.data())[..2], [Event::UserDeleted, Event::BackupRestored]);
    // The next one gets the next number.
    SqliteStore::open(&t.data()).unwrap().delete_user("u-dora", &[]).unwrap();
    assert_eq!(people(&t.data()).1.last(), Some(&("u-dora".to_string(), 4)));

    // That database is lost: the newest backup knows, except what came after it, and the operator is told.
    t.create().unwrap();
    std::fs::remove_dir_all(t.data()).unwrap();
    let restored = backup::restore(&old, &t.data(), false, false).unwrap();
    assert_eq!(restored.deleted_again, former(&[("u-carl", 3), ("u-dora", 4)]));
    assert!(restored.deletions_unknown.unwrap().contains("no database"));
    assert_eq!(people(&t.data()).0, ["u-anna"]);

    // On purpose, for somebody deleted by mistake.
    let restored = backup::restore(&old, &t.data(), true, true).unwrap();
    assert_eq!((restored.deleted_again, restored.deletions_unknown), (vec![], None));
    assert_eq!(people(&t.data()), (vec!["u-anna".into(), "u-carl".into(), "u-dora".into()], former(&[("u-bob", 1)])));
}

#[test]
fn a_deleted_name_is_not_left_in_the_files() {
    let t = Temp::new("traces");
    let store = store_with(&t.data(), &["One"], 1);
    for n in 0..60 {
        let u = User { username: format!("somebody{n}@example.org"), name: format!("Zacharias Quill {n}"), ..user(&format!("u-{n}")) };
        store.create_user(&u, &[]).unwrap();
        let name = Some(format!("Zacharias Quill the Longer {n}"));
        store.update_user(&u.id, &UserChange { name, ..UserChange::default() }, &[]).unwrap();
    }
    let traces = || {
        let there = |bytes: &[u8], word: &str| bytes.windows(word.len()).any(|w| w == word.as_bytes());
        let files = ["beam.db", "beam.db-wal"].map(|f| std::fs::read(t.data().join(f)).unwrap());
        files.iter().any(|f| there(f, "Quill") || there(f, "@example.org"))
    };
    assert!(traces());
    for n in 0..60 {
        store.delete_user(&format!("u-{n}"), &[]).unwrap();
    }
    assert!(!traces());
}

fn run(t: &Temp, vars: &[(&str, &str)], args: &[&str]) -> (bool, String) {
    let Output { status, stdout, stderr } = Process::new(env!("CARGO_BIN_EXE_beam-server"))
        .args(args)
        .env("BEAM_DATA_DIR", t.data())
        .env("BEAM_BACKUP_DIR", t.backups())
        .env("BEAM_LISTEN", "127.0.0.1:0")
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    (status.success(), format!("{}{}", String::from_utf8_lossy(&stdout), String::from_utf8_lossy(&stderr)))
}

#[test]
fn the_program_backs_up_checks_and_restores() {
    let t = Temp::new("program");
    drop(store_with(&t.data(), &["One"], 2));
    // The server makes the first backup by itself.
    let mut server = Process::new(env!("CARGO_BIN_EXE_beam-server"))
        .env("BEAM_DATA_DIR", t.data())
        .env("BEAM_BACKUP_DIR", t.backups())
        .env("BEAM_LISTEN", "127.0.0.1:0")
        .env("BEAM_LOG", "warn")
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !t.backups().is_dir() || backup::list(&t.backups()).unwrap().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(60), "no backup");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Another process, next to the running server.
    let (ok, out) = run(&t, &[], &["backup"]);
    assert!(ok && out.contains("1 models, 1 users") && out.contains("checked"), "{out}");
    let (ok, out) = run(&t, &[], &["verify-backup"]);
    assert!(ok && out.contains("is good") && out.contains("version 2"), "{out}");
    let (ok, out) = run(&t, &[], &["backups"]);
    assert!(ok && out.lines().count() == 2, "{out}");
    let name = out.split_whitespace().next().unwrap().to_string();
    let (ok, out) = run(&t, &[], &["restore", &name, "--replace"]);
    assert!(!ok && out.contains("in use"), "{out}");
    // A second server on the same folder.
    let (ok, out) = run(&t, &[], &[]);
    assert!(!ok && out.contains("in use by another beam-server"), "{out}");
    server.kill().unwrap();
    server.wait().unwrap();
    // The server's own backup and the one by command.
    assert_eq!(events(&t.data())[..2], [Event::BackupMade, Event::BackupMade]);
    let (ok, out) = run(&t, &[], &["restore", &name]);
    assert!(!ok && out.contains("no model in it is newer"), "{out}");
    let (ok, out) = run(&t, &[], &["restore", &name, "--replace"]);
    assert!(ok && out.contains("before-restore-") && !out.contains("deleted again") && !out.contains("CAN BE BACK"), "{out}");
    SqliteStore::open(&t.data()).unwrap().delete_user("u-anna", &[]).unwrap();
    let (ok, out) = run(&t, &[], &["restore", &name, "--replace"]);
    assert!(ok && out.contains("Former user #1 (u-anna)"), "{out}");
    let (ok, out) = run(&t, &[], &["restore", &name, "--replace", "--with-deleted-users"]);
    assert!(ok && !out.contains("deleted again"), "{out}");
    assert_eq!(people(&t.data()), (vec!["u-anna".into()], vec![]));

    std::fs::write(t.backups().join(&name).join("beam.db"), "x").unwrap();
    let (ok, out) = run(&t, &[], &["verify-backup", &name]);
    assert!(!ok && out.contains("not usable"), "{out}");
    for (vars, args, expected) in [
        (&[("BEAM_STORE", "file"), ("BEAM_BACKUP_DIR", "")][..], &["backup"][..], "stop the server and copy data_dir"),
        (&[("BEAM_STORE", "file")], &[], "stop the server and copy data_dir"),
        (&[("BEAM_BACKUP_DIR", "")], &["backup"], "BEAM_BACKUP_DIR"),
        (&[], &["back"], "unknown command"),
        (&[], &["restore"], "unknown command"),
    ] {
        let (ok, out) = run(&t, vars, args);
        assert!(!ok && out.contains(expected), "{args:?}: {out}");
    }
}

/// How long the store takes per change on a large model, alone and during backups. A measurement, not
/// a test: `cargo test --release -p beam-server --features sqlite --test backup -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn measure_editing_during_a_backup() {
    let elements = 50_000;
    let model = {
        let mut xml = String::from(
            r#"<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="Large" id="m" version="5.0.0"><folder name="Business" id="fb" type="business">"#,
        );
        for i in 0..elements {
            xml.push_str(&format!(r#"<element xsi:type="archimate:BusinessActor" name="Actor number {i}" id="e{i}"><documentation>What this actor does, in a sentence or two.</documentation></element>"#));
        }
        xml.push_str(r#"</folder><folder name="Relations" id="fr" type="relations">"#);
        for i in 0..elements {
            xml.push_str(&format!(r#"<element xsi:type="archimate:AssociationRelationship" id="r{i}" source="e{i}" target="e{}"/>"#, (i * 7 + 1) % elements));
        }
        xml.push_str("</folder></archimate:model>");
        archive::load(xml.as_bytes()).unwrap()
    };
    let t = Temp::new("measure");
    let store = store_with(&t.data(), &[], 0);
    for n in 0..3 {
        let info = beam_server::store::ModelInfo { id: format!("m-{n}"), name: format!("Large {n}"), created: n, created_by: "u-anna".into() };
        store.create_model(&info, "u-anna", &archive::save(&model), &[]).unwrap();
    }
    let mut ed = Editor::new(model, 5);
    let mut times = |during: &dyn Fn() -> bool| {
        let mut out = Vec::new();
        while during() {
            let n = ed.log().len();
            ed.execute(Command::Rename { id: format!("e{}", n % elements), name: format!("Renamed {n}") }).unwrap();
            let start = Instant::now();
            store.append("m-0", ed.log().last().unwrap()).unwrap();
            out.push(start.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        out.sort_unstable();
        out
    };
    let show = |what: &str, t: &[Duration]| {
        println!("{what}: {} changes, median {:.1?}, 95 % {:.1?}, longest {:.1?}", t.len(), t[t.len() / 2], t[t.len() * 95 / 100], t[t.len() - 1])
    };
    let start = Instant::now();
    show("alone", &times(&|| start.elapsed() < Duration::from_secs(5)));
    let running = Arc::new(AtomicBool::new(true));
    let backup = std::thread::spawn({
        let (data, backups, running) = (t.data(), t.backups(), running.clone());
        move || {
            let start = Instant::now();
            let made = backup::create(&data, &backups, 30, 12).unwrap();
            running.store(false, Ordering::Relaxed);
            (start.elapsed(), made)
        }
    });
    show("during the backup", &times(&|| running.load(Ordering::Relaxed)));
    let (took, made) = backup.join().unwrap();
    println!("the backup of 3 models with {elements} elements and {elements} relationships each: {took:.1?}, {} MB", made.manifest.size() >> 20);
}
