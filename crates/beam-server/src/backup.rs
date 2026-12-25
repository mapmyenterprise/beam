//! Backup and restore of the SQLite store (backlog 72; for operators: `docs/operations/server.md`).
//!
//! A backup is a folder `beam-<UTC time>` in `backup_dir`:
//!
//! ```text
//! beam-20261224T020000Z/manifest.json                    what is in it: every file with size and BLAKE2b hash
//!                      /beam.db                          the whole database at one moment
//!                      /models/<id> <name>.archimate     every model as it is then, for Archi
//!                      /models/<id> <name>.history.jsonl its transactions, one per line
//! ```
//!
//! - It is written as `.partial-<name>`, read back completely ([`verify`]), and only then gets its name:
//!   a folder with the name of a backup is a complete one.
//! - The copy of the database is made with `VACUUM INTO` over a connection of its own, and the models
//!   are read from that copy: editing goes on, and the files and the database are the same moment.
//! - Old backups are deleted only after a new one has passed, and never when a model in it could not
//!   be read.
//! - One backup at a time per folder and one server per data folder: file locks, which the operating
//!   system takes back when the process ends.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use archimate_core::archive;
use blake2::{Blake2b512, Digest};
use serde::{Deserialize, Serialize};

use crate::status::BackupState;
use crate::store::{audit_in, copy_database, delete_again, is_in_use, AuditEntry, Event, ModelInfo, SqliteStore, Store};
use crate::{civil, hub, App};

/// Format of `manifest.json`; a newer one is refused.
const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";
const DATABASE: &str = "beam.db";
const PARTIAL: &str = ".partial-";
const DELETING: &str = ".deleting-";
/// A backup does not start when it could leave less than this on the disk.
const RESERVE: u64 = 100 << 20;
const DAY: i64 = 86_400;
/// Backups this close to the newest one are all kept, so one made before an upgrade survives the
/// next ones of that day.
const KEEP_ALL: i64 = 2 * DAY;

type Result<T> = std::result::Result<T, String>;

fn at(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub beam_backup: u32,
    /// The version of the server that made it.
    pub server: String,
    /// The database's schema version.
    pub schema: usize,
    pub users: usize,
    pub models: Vec<ModelEntry>,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub version: u64,
    /// The lines of its history file.
    pub transactions: u64,
    /// Its files, from the backup's folder.
    pub file: String,
    pub history: String,
    /// Why there are no files of it: it could not be read, not even in the database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    /// From the backup's folder, with `/`.
    pub path: String,
    pub size: u64,
    /// BLAKE2b-512 in hex: what `b2sum` prints.
    pub blake2b: String,
}

/// What [`verify`] found.
#[derive(Debug)]
pub struct Report {
    pub manifest: Manifest,
    /// The backup is not what it says it is, or damaged: do not use it.
    pub problems: Vec<String>,
    /// Models that could not be read when it was made; the rest of the backup is good.
    pub unreadable: Vec<String>,
}

/// A backup that was made.
#[derive(Debug)]
pub struct Made {
    pub path: PathBuf,
    pub manifest: Manifest,
    pub unreadable: Vec<String>,
    pub deleted: Vec<String>,
    /// Deleting old backups failed; the new one is good.
    pub not_deleted: Option<String>,
}

/// A folder in `backup_dir` with the name of a backup.
#[derive(Debug)]
pub struct Listed {
    pub name: String,
    /// Seconds since 1970, from the name.
    pub time: i64,
    pub manifest: Result<Manifest>,
}

// ───────────────────────── making a backup ─────────────────────────

/// Back up the database in `data_dir`, which a server may be using, into a new folder in
/// `backup_dir`; then delete the backups beyond `daily` and `monthly`. On an error nothing is
/// deleted, and what was written of the new backup is removed.
pub fn create(data_dir: &Path, backup_dir: &Path, daily: usize, monthly: usize) -> Result<Made> {
    let db = data_dir.join(DATABASE);
    if !db.is_file() {
        return Err(format!("{}: there is no database", db.display()));
    }
    create_private_dir(backup_dir)?;
    let _lock = lock(&backup_dir.join(".lock"))?.ok_or("another backup is being made")?;
    for name in folder_names(backup_dir)?.iter().filter(|n| n.starts_with(PARTIAL) || n.starts_with(DELETING)) {
        remove_dir(&backup_dir.join(name))?;
    }
    check_space(needed(&db), fs4::available_space(backup_dir).map_err(at(backup_dir))?)?;

    let mut time = now();
    while backup_dir.join(name_of(time)).exists() {
        time += 1;
    }
    let name = name_of(time);
    let partial = backup_dir.join(format!("{PARTIAL}{name}"));
    let written = write(&db, &partial).and_then(|()| {
        let report = verify(&partial)?;
        match report.problems.is_empty() {
            true => Ok(report),
            false => Err(format!("the new backup did not pass its check: {}", report.problems.join("; "))),
        }
    });
    let report = match written {
        Ok(r) => r,
        Err(e) => {
            return Err(match remove_dir(&partial) {
                Ok(()) => e,
                Err(left) => format!("{e}; what was written is still there: {left}"),
            })
        }
    };
    let path = backup_dir.join(&name);
    fs::rename(&partial, &path).map_err(at(&path))?;
    sync_dir(backup_dir)?;

    let mut made = Made { path, manifest: report.manifest, unreadable: report.unreadable, deleted: Vec::new(), not_deleted: None };
    if made.unreadable.is_empty() {
        if let Err(e) = prune(backup_dir, &name, daily, monthly, &mut made.deleted) {
            made.not_deleted = Some(e);
        }
    }
    Ok(made)
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// [`create`] by command, beside a server or without one, with an entry in the audit log.
pub fn create_by_command(data_dir: &Path, backup_dir: &Path, daily: usize, monthly: usize) -> Result<Made> {
    let made = create(data_dir, backup_dir, daily, monthly);
    let entry = match &made {
        Ok(made) => made.entry("command"),
        Err(_) => AuditEntry::now(Event::BackupFailed, None).with("by", "command"),
    };
    let db = data_dir.join(DATABASE);
    if db.is_file() {
        if let Err(e) = audit_in(&db, &[entry]) {
            eprintln!("beam-server: this is not in the audit log: {e}");
        }
    }
    made
}

/// The most a backup of `db` can take: a copy of the database, and its models and history once more
/// as text.
fn needed(db: &Path) -> u64 {
    let size = |p: PathBuf| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    2 * (size(db.to_path_buf()) + size(beside(db, "-wal")))
}

fn check_space(needed: u64, free: u64) -> Result<()> {
    if free < needed.saturating_add(RESERVE) {
        return Err(format!("not enough disk space: {} MB free, a backup can take {} MB and must leave {} MB", free >> 20, (needed >> 20) + 1, RESERVE >> 20));
    }
    Ok(())
}

/// Write the whole backup into the new folder `dir`.
fn write(db: &Path, dir: &Path) -> Result<()> {
    create_private_dir(&dir.join("models"))?;
    let copy = dir.join(DATABASE);
    create_private(&copy)?;
    copy_database(db, &copy).map_err(|e| format!("copying the database: {e}"))?;
    File::options().write(true).open(&copy).and_then(|f| f.sync_all()).map_err(at(&copy))?;

    let store = SqliteStore::open_read_only(&copy).map_err(text)?;
    let mut files = vec![hash_file(&copy, DATABASE)?];
    let mut models = Vec::new();
    for info in store.models().map_err(text)? {
        let stem = format!("models/{}", file_stem(&info)?);
        let mut entry = ModelEntry {
            version: store.version(&info.id).map_err(text)?,
            transactions: 0,
            file: format!("{stem}.archimate"),
            history: format!("{stem}.history.jsonl"),
            error: None,
            id: info.id,
            name: info.name,
        };
        match read_model(&store, &entry.id) {
            Ok((_, bytes)) => {
                let mut out = Output::create(dir, &entry.file)?;
                out.write_all(&bytes).map_err(at(dir))?;
                files.push(out.finish()?);
            }
            Err(e) => entry.error = Some(e),
        }
        if entry.error.is_none() {
            let mut out = Output::create(dir, &entry.history)?;
            let mut failed = None;
            let read = store.each_transaction(&entry.id, 0, |t| {
                entry.transactions += 1;
                let line = serde_json::to_string(&t).map_err(crate::store::backend)?;
                writeln!(out, "{line}").map_err(|e| {
                    failed = Some(format!("{}: {e}", entry.history));
                    crate::store::backend(e)
                })
            });
            files.push(out.finish()?);
            match (failed, read) {
                (Some(e), _) => return Err(e),
                (None, Err(e)) => entry.error = Some(format!("its history: {e}")),
                (None, Ok(())) => {}
            }
        }
        models.push(entry);
    }
    let manifest = Manifest {
        beam_backup: FORMAT,
        server: env!("CARGO_PKG_VERSION").into(),
        schema: store.schema().map_err(text)?,
        users: store.users().map_err(text)?.len(),
        models,
        files,
    };
    let mut out = Output::create(dir, MANIFEST)?;
    out.write_all(&serde_json::to_vec_pretty(&manifest).map_err(text)?).map_err(at(dir))?;
    out.finish()?;
    sync_dir(&dir.join("models"))?;
    sync_dir(dir)
}

/// The model as the server would load it, replaying its transactions: its version and its file as
/// Archi saves it.
fn read_model(store: &SqliteStore, id: &str) -> Result<(u64, Vec<u8>)> {
    // One model that makes the core panic must not cost the backup of the others.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (authority, _) = hub::load(store, id)?;
        Ok((authority.version(), archive::save(authority.model())))
    }))
    .unwrap_or_else(|_| Err("reading it failed".into()))
}

/// `<id> <name>` for a file name. The id keeps the names apart (also where case does not count) and
/// in front keeps them from being one Windows reserves; of the model's name, whatever a path or a
/// shell could read as something else becomes `_`.
fn file_stem(model: &ModelInfo) -> Result<String> {
    if model.id.is_empty() || model.id.len() > 64 || !model.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(format!("the database has a model with the id {:?}, which no server gives", model.id));
    }
    let mut name = String::new();
    for c in model.name.trim().chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }) {
        if name.len() + c.len_utf8() > 80 {
            break;
        }
        name.push(c);
    }
    Ok(format!("{} {}", model.id, name).trim_end().to_string())
}

// ───────────────────────── which backups to keep ─────────────────────────

/// Of backups made at `times` (seconds since 1970) the ones to delete: not the last one of each of
/// the latest `daily` days and `monthly` months that have any, nor one within two days of the newest.
fn to_delete(times: &[i64], daily: usize, monthly: usize) -> Vec<i64> {
    let mut newest_first = times.to_vec();
    newest_first.sort_unstable_by(|a, b| b.cmp(a));
    let newest = newest_first.first().copied().unwrap_or(0);
    let (mut days, mut months) = (BTreeSet::new(), BTreeSet::new());
    newest_first.retain(|&t| {
        let day = t.div_euclid(DAY);
        let (year, month, _) = civil(day);
        let of_day = days.len() < daily && days.insert(day);
        let of_month = months.len() < monthly && months.insert((year, month));
        !(of_day || of_month || newest - t <= KEEP_ALL)
    });
    newest_first
}

fn prune(backup_dir: &Path, new: &str, daily: usize, monthly: usize, deleted: &mut Vec<String>) -> Result<()> {
    // A folder without a readable manifest is not counted and not touched.
    let times: Vec<i64> = list(backup_dir)?.iter().filter(|b| b.manifest.is_ok()).map(|b| b.time).collect();
    for name in to_delete(&times, daily, monthly).into_iter().map(name_of).filter(|n| n != new) {
        // It loses its name first: half deleted, it is no backup any more.
        let going = backup_dir.join(format!("{DELETING}{name}"));
        fs::rename(backup_dir.join(&name), &going).map_err(at(&going))?;
        remove_dir(&going)?;
        deleted.push(name);
    }
    Ok(())
}

/// The backups in `backup_dir`, oldest first.
pub fn list(backup_dir: &Path) -> Result<Vec<Listed>> {
    let mut out: Vec<Listed> = folder_names(backup_dir)?
        .into_iter()
        .filter_map(|name| Some(Listed { time: time_of(&name)?, manifest: read_manifest(&backup_dir.join(&name)), name }))
        .collect();
    out.sort_by_key(|b| b.time);
    Ok(out)
}

/// The folders in `dir`, without links.
fn folder_names(dir: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(at(dir))? {
        let entry = entry.map_err(at(dir))?;
        if entry.file_type().map_err(at(dir))?.is_dir() {
            out.extend(entry.file_name().into_string().ok());
        }
    }
    Ok(out)
}

// ───────────────────────── checking a backup ─────────────────────────

fn read_manifest(dir: &Path) -> Result<Manifest> {
    let path = dir.join(MANIFEST);
    let bytes = fs::read(&path).map_err(at(&path))?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if manifest.beam_backup > FORMAT {
        return Err(format!("{}: made by a newer server ({})", path.display(), manifest.server));
    }
    Ok(manifest)
}

/// Read the whole backup in `dir` and compare it with its manifest: every file's hash, SQLite's
/// integrity check, every model loaded from the database (its transactions replayed) and from its
/// file, which must be the same model, and the length of every history. Writes nothing.
///
/// This finds damage. Against someone who changes a backup on purpose and its manifest with it, only
/// a copy they cannot change helps.
pub fn verify(dir: &Path) -> Result<Report> {
    let manifest = read_manifest(dir)?;
    let mut problems = Vec::new();

    // What is there against what should be there. Paths are taken from the folder, never from the manifest.
    let mut listed: BTreeMap<&str, &FileEntry> = manifest.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut present = BTreeSet::new();
    for path in file_paths(dir)? {
        match listed.remove(path.as_str()) {
            None if path == MANIFEST => {}
            None => problems.push(format!("{path:?} is not in the manifest")),
            Some(entry) if hash_file(&dir.join(&path), &path)? != *entry => problems.push(format!("{path:?} has changed")),
            Some(_) => drop(present.insert(path)),
        }
    }
    problems.extend(listed.keys().map(|path| format!("{path:?} is missing")));

    let unreadable = manifest.models.iter().filter_map(|m| m.error.as_ref().map(|e| format!("{} {:?}: {e}", m.id, m.name))).collect();
    if present.contains(DATABASE) {
        if let Err(e) = verify_models(dir, &manifest, &present, &mut problems) {
            problems.push(e);
        }
    } else if manifest.files.iter().all(|f| f.path != DATABASE) {
        problems.push("there is no database in it".into());
    }
    Ok(Report { manifest, problems, unreadable })
}

fn verify_models(dir: &Path, manifest: &Manifest, present: &BTreeSet<String>, problems: &mut Vec<String>) -> Result<()> {
    let store = SqliteStore::open_read_only(&dir.join(DATABASE)).map_err(text)?;
    problems.extend(store.check().map_err(text)?.into_iter().map(|p| format!("the database: {p}")));
    let mut expected: BTreeMap<&str, &ModelEntry> = manifest.models.iter().map(|m| (m.id.as_str(), m)).collect();
    for info in store.models().map_err(text)? {
        let Some(entry) = expected.remove(info.id.as_str()) else {
            problems.push(format!("the model {:?} is in the database, not in the manifest", info.id));
            continue;
        };
        if entry.error.is_some() {
            continue;
        }
        if let Err(e) = verify_model(dir, &store, entry, present) {
            problems.push(format!("the model {} {:?}: {e}", entry.id, entry.name));
        }
    }
    problems.extend(expected.keys().map(|id| format!("the model {id:?} is not in the database")));
    Ok(())
}

fn verify_model(dir: &Path, store: &SqliteStore, entry: &ModelEntry, present: &BTreeSet<String>) -> Result<()> {
    let read = |path: &String| match present.contains(path) {
        true => fs::read(dir.join(path)).map_err(at(dir)),
        false => Err(format!("{path:?} is not usable")),
    };
    let (version, from_database) = read_model(store, &entry.id)?;
    if version != entry.version {
        return Err(format!("version {version} in the database, {} in the manifest", entry.version));
    }
    let from_file = read(&entry.file)?;
    // Another version of Beam may have written the file: compare what it says, not its bytes.
    let same = from_file == from_database || {
        let normal = |bytes: &[u8]| archive::load_kept(bytes).map(|m| archive::save(&m)).map_err(text);
        normal(&from_file)? == normal(&from_database)?
    };
    if !same {
        return Err("the file is another state than the database".into());
    }
    let lines = read(&entry.history)?.iter().filter(|b| **b == b'\n').count() as u64;
    let mut stored = 0;
    store
        .each_transaction(&entry.id, 0, |_| {
            stored += 1;
            Ok(())
        })
        .map_err(text)?;
    if (lines, stored) != (entry.transactions, entry.transactions) {
        return Err(format!("{lines} changes in the history, {stored} in the database, {} in the manifest", entry.transactions));
    }
    Ok(())
}

/// Every file of a backup, from its folder, with `/`. Anything a backup has no place for is an error.
fn file_paths(dir: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (folder, prefix) in [(dir.to_path_buf(), ""), (dir.join("models"), "models/")] {
        for entry in fs::read_dir(&folder).map_err(at(&folder))? {
            let entry = entry.map_err(at(&folder))?;
            let kind = entry.file_type().map_err(at(&folder))?;
            let name = entry.file_name().into_string().map_err(|n| format!("{n:?} does not belong into a backup"))?;
            match (kind.is_file(), kind.is_dir() && prefix.is_empty() && name == "models") {
                (true, _) => out.push(format!("{prefix}{name}")),
                (_, true) => {}
                _ => return Err(format!("{:?} does not belong into a backup", format!("{prefix}{name}"))),
            }
        }
    }
    Ok(out)
}

// ───────────────────────── restoring ─────────────────────────

/// What [`restore`] did.
#[derive(Debug)]
pub struct Restored {
    pub manifest: Manifest,
    pub unreadable: Vec<String>,
    /// Where the database that was there is now.
    pub moved: Option<PathBuf>,
    /// Why the restore is not in the audit log.
    pub not_noted: Option<String>,
    /// Accounts of the backup that were deleted since, and are again: id and n of "Former user #n".
    pub deleted_again: Vec<(String, u64)>,
    /// Why accounts deleted since the backup may be back.
    pub deletions_unknown: Option<String>,
}

/// Put the database of the backup `backup` into `data_dir`. The backup must pass its check, and no
/// server may be using the folder. A database that is there is never deleted: without `replace` this
/// refuses and says what it has that the backup does not; with it, it is moved aside.
///
/// Accounts deleted since the backup are deleted again, with the same number, unless `with_deleted_users`:
/// who they are is in the database that is there and in the newest backup beside this one.
pub fn restore(backup: &Path, data_dir: &Path, replace: bool, with_deleted_users: bool) -> Result<Restored> {
    create_private_dir(data_dir)?;
    let _lock = lock_data(data_dir)?;
    let db = data_dir.join(DATABASE);
    let there = db.exists();
    if there {
        match is_in_use(&db) {
            Ok(true) => return Err(format!("{} is in use: stop the server (and Litestream) first", db.display())),
            // Damaged, perhaps: that can be why it is to be replaced. A server that has it open holds the lock.
            Ok(false) | Err(_) if replace => {}
            state => return Err(refusal(&db, state.err().map(text), read_manifest(backup)?)),
        }
    }
    let report = verify(backup)?;
    if !report.problems.is_empty() {
        return Err(format!("the backup is not usable: {}", report.problems.join("; ")));
    }
    let entry = report.manifest.files.iter().find(|f| f.path == DATABASE).ok_or("the backup has no database")?;

    // Next to its place first, so that the last step is only a rename.
    let new = data_dir.join("beam.db.restoring");
    if new.exists() {
        fs::remove_file(&new).map_err(at(&new))?;
    }
    let copied = copy_file(&backup.join(DATABASE), &new).and_then(|()| match hash_file(&new, DATABASE)? == *entry {
        true => Ok(()),
        false => Err(format!("{}: not the file that was in the backup", new.display())),
    });
    if let Err(e) = copied {
        fs::remove_file(&new).ok();
        return Err(e);
    }
    // Into the database that is put back, before it is in its place. A restore does not fail for it.
    let entry = AuditEntry::now(Event::BackupRestored, None).with("by", "command").with("backup", name(backup));
    let not_noted = match audit_in(&new, &[entry]) {
        Ok(true) => None,
        Ok(false) => Some("the backup is from before there was one".into()),
        Err(e) => Some(text(e)),
    };
    // Nor for this: in an emergency the models come first, and the operator is told.
    let (deleted_again, deletions_unknown) = match with_deleted_users {
        true => (Vec::new(), None),
        false => {
            let (former, unknown) = deleted_since(there.then_some(&db), backup);
            match delete_again(&new, &former) {
                Ok(deleted) => (deleted, unknown),
                Err(e) => (Vec::new(), Some(text(e))),
            }
        }
    };
    // The write-ahead log and Litestream's notes belong to the old database, also when it is gone.
    let old: Vec<PathBuf> =
        ["beam.db", "beam.db-wal", "beam.db-shm", ".beam.db-litestream"].map(|n| data_dir.join(n)).into_iter().filter(|p| p.exists()).collect();
    let mut moved = None;
    if !old.is_empty() {
        let mut time = now();
        let aside = loop {
            let path = data_dir.join(format!("before-restore-{}", stamp(time)));
            if !path.exists() {
                break path;
            }
            time += 1;
        };
        create_private_dir(&aside)?;
        for path in &old {
            let to = aside.join(path.file_name().expect("has a name"));
            fs::rename(path, &to).map_err(|e| format!("{}: {e}; what is already moved is in {}", path.display(), aside.display()))?;
        }
        moved = Some(aside);
    }
    fs::rename(&new, &db).map_err(at(&db))?;
    sync_dir(data_dir)?;
    Ok(Restored { manifest: report.manifest, unreadable: report.unreadable, moved, not_noted, deleted_again, deletions_unknown })
}

/// Everyone known as deleted to the database `there` that is replaced and to the newest usable backup
/// beside `backup`; and why somebody can be missing.
fn deleted_since(there: Option<&PathBuf>, backup: &Path) -> (Vec<(String, u64)>, Option<String>) {
    let former = |db: &Path| SqliteStore::open_read_only(db).and_then(|s| s.former_users()).map_err(text);
    let (mut known, unknown) = match there.map(|db| former(db)) {
        Some(Ok(former)) => (former, None),
        Some(Err(e)) => (Vec::new(), Some(format!("the database that was there cannot be read: {e}"))),
        None => (Vec::new(), Some("there was no database here".into())),
    };
    let folder = fs::canonicalize(backup).ok().and_then(|p| Some(p.parent()?.to_path_buf()));
    let beside = folder.and_then(|dir| {
        let found = list(&dir).ok()?;
        found.iter().rev().filter(|b| b.manifest.is_ok()).find_map(|b| former(&dir.join(&b.name).join(DATABASE)).ok())
    });
    for (id, number) in beside.into_iter().flatten() {
        if known.iter().all(|(k, _)| *k != id) {
            known.push((id, number));
        }
    }
    (known, unknown)
}

/// Why `db` is not overwritten: what it has that the backup does not.
fn refusal(db: &Path, unreadable: Option<String>, backup: Manifest) -> String {
    let versions: BTreeMap<&str, u64> = backup.models.iter().map(|m| (m.id.as_str(), m.version)).collect();
    let newer = || -> crate::store::Result<Vec<String>> {
        let store = SqliteStore::open_read_only(db)?;
        let mut out = Vec::new();
        for m in store.models()? {
            let version = store.version(&m.id)?;
            match versions.get(m.id.as_str()) {
                None => out.push(format!("{:?} is not in the backup", m.name)),
                Some(old) if version > *old => out.push(format!("{:?} has {} later changes", m.name, version - old)),
                Some(_) => {}
            }
        }
        Ok(out)
    };
    let found = match unreadable.map_or_else(|| newer().map_err(text), Err) {
        Ok(list) if list.is_empty() => "no model in it is newer than the backup".into(),
        Ok(list) => format!("it is newer than the backup: {}", list.join(", ")),
        Err(e) => format!("it cannot be read ({e})"),
    };
    format!("{} is there already; {found}. With --replace it is moved aside, not deleted", db.display())
}

// ───────────────────────── the daily backup ─────────────────────────

/// How long after a failed backup the next try is.
const RETRY: Duration = Duration::from_secs(3600);

/// Make a backup every day at `backup_time` while the server runs, if a `backup_dir` is configured, and
/// keep [`App::backups`](crate::AppInner) up to date. Whether one is due is read from the folder, so a day the server was down is
/// caught up on, and a backup made by command counts.
pub fn start_schedule(app: &App) {
    let (app, config) = (app.clone(), &app.config);
    let (Some(dir), Some(minute)) = (config.backup_dir.clone(), config.backup_minute()) else { return };
    let (state, data) = (app.backups.clone(), config.data_dir.clone());
    let (daily, monthly) = (config.backup_keep_daily, config.backup_keep_monthly);
    tracing::info!(dir = %dir.display(), time = %config.backup_time, daily, monthly, "a backup every day");
    // A thread, not a task: a backup takes as long as it takes, and stopping the server ends it.
    std::thread::spawn(move || {
        let mut failed: Option<std::time::Instant> = None;
        loop {
            let waiting = failed.is_some_and(|t| t.elapsed() < RETRY);
            let run = || -> Result<Option<Made>> {
                let times = look(&dir, &state)?;
                if waiting || !is_due(now(), minute, &times) {
                    return Ok(None);
                }
                let made = create(&data, &dir, daily, monthly)?;
                look(&dir, &state)?;
                Ok(Some(made))
            };
            let started = std::time::Instant::now();
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err("the backup stopped unexpectedly".into())) {
                Ok(Some(made)) => {
                    failed = None;
                    made.log(started.elapsed());
                    app.note_now(&made.entry("schedule"));
                }
                Ok(None) => {}
                // The folder still cannot be read: that is said once an hour.
                Err(_) if waiting => {}
                Err(e) => {
                    tracing::error!(error = %e, "THE BACKUP FAILED; the earlier ones are untouched, the next try is in an hour");
                    state.failed(now(), e);
                    app.note_now(&AuditEntry::now(Event::BackupFailed, None).with("by", "schedule"));
                    failed = Some(std::time::Instant::now());
                }
            }
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}

/// The times of the usable backups in `dir`; the newest goes into `state`.
fn look(dir: &Path, state: &BackupState) -> Result<Vec<i64>> {
    // No folder yet: no backup yet.
    let found = if dir.exists() { list(dir)? } else { Vec::new() };
    let good: Vec<(i64, Manifest)> = found.into_iter().filter_map(|b| Some((b.time, b.manifest.ok()?))).collect();
    // One from the future says nothing about today.
    let newest = good.iter().rev().find(|(t, _)| *t <= now() + 3600);
    state.found(newest.map(|(t, m)| (*t, m.models.iter().filter(|m| m.error.is_some()).map(|m| m.name.clone()).collect())));
    Ok(good.into_iter().map(|(t, _)| t).collect())
}

impl Made {
    /// For the audit log, which is not in this backup yet.
    fn entry(&self, by: &str) -> AuditEntry {
        let entry = AuditEntry::now(Event::BackupMade, None).with("by", by).with("backup", name(&self.path)).with("models", self.manifest.models.len());
        if self.unreadable.is_empty() {
            return entry;
        }
        entry.with("unreadable", self.unreadable.len())
    }

    fn log(&self, took: Duration) {
        tracing::info!(backup = %self.path.display(), models = self.manifest.models.len(), bytes = self.manifest.size(), deleted = self.deleted.len(), ms = took.as_millis() as u64, "backup made and checked");
        for m in &self.unreadable {
            tracing::error!(model = %m, "a model could not be read: only the database in the backup has it, and old backups are kept");
        }
        if let Some(e) = &self.not_deleted {
            tracing::error!(error = %e, "deleting old backups failed");
        }
    }
}

impl Manifest {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Is there no backup since the last time it was `minute` o'clock (UTC)? One from the future (the
/// clock was wrong) does not count, or there would be none until then.
fn is_due(now: i64, minute: u32, times: &[i64]) -> bool {
    let minute = i64::from(minute) * 60;
    let last = (now - minute).div_euclid(DAY) * DAY + minute;
    !times.iter().any(|t| (last..=now + 3600).contains(t))
}

// ───────────────────────── locks, files, time ─────────────────────────

/// Held by whoever writes to a data folder: a server while it runs, a restore.
pub fn lock_data(data_dir: &Path) -> Result<File> {
    lock(&data_dir.join("beam.lock"))?.ok_or_else(|| format!("{} is in use by another beam-server", data_dir.display()))
}

/// An exclusive lock on the file `path`, until the returned file is closed; `None` if someone has it.
fn lock(path: &Path) -> Result<Option<File>> {
    let file = File::options().create(true).truncate(false).write(true).open(path).map_err(at(path))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        // Some network file systems have no locks.
        Err(TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Unsupported => {
            tracing::warn!(path = %path.display(), "this file system has no locks: nothing stops a second server or backup here");
            Ok(Some(file))
        }
        Err(TryLockError::Error(e)) => Err(at(path)(e)),
    }
}

/// A file of a backup being written, hashed on the way.
struct Output {
    path: String,
    file: BufWriter<File>,
    hash: Blake2b512,
    size: u64,
}

impl Output {
    fn create(dir: &Path, path: &str) -> Result<Output> {
        Ok(Output { path: path.into(), file: BufWriter::new(create_private(&dir.join(path))?), hash: Blake2b512::new(), size: 0 })
    }

    fn finish(self) -> Result<FileEntry> {
        let file = self.file.into_inner().map_err(|e| format!("{}: {}", self.path, e.error()))?;
        file.sync_all().map_err(|e| format!("{}: {e}", self.path))?;
        Ok(FileEntry { path: self.path, size: self.size, blake2b: hex(&self.hash.finalize()) })
    }
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(bytes)?;
        self.hash.update(&bytes[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn hash_file(path: &Path, name: &str) -> Result<FileEntry> {
    let mut file = File::open(path).map_err(at(path))?;
    let (mut hash, mut size, mut buffer) = (Blake2b512::new(), 0, vec![0u8; 1 << 16]);
    loop {
        let n = file.read(&mut buffer).map_err(at(path))?;
        if n == 0 {
            return Ok(FileEntry { path: name.into(), size, blake2b: hex(&hash.finalize()) });
        }
        hash.update(&buffer[..n]);
        size += n as u64;
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn copy_file(from: &Path, to: &Path) -> Result<()> {
    let mut input = File::open(from).map_err(at(from))?;
    let mut output = create_private(to)?;
    std::io::copy(&mut input, &mut output).map_err(at(to))?;
    output.sync_all().map_err(at(to))
}

/// A new file only the server's own user can read: a backup has the password hashes.
fn create_private(path: &Path) -> Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map_err(at(path))
}

/// Create a folder, with those above it, for the server's own user only; one that is there stays as it is.
fn create_private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path).map_err(at(path))
}

fn remove_dir(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(at(path)(e)),
        _ => Ok(()),
    }
}

/// Make new names in a folder last (Windows has no such call and does it by itself).
fn sync_dir(path: &Path) -> Result<()> {
    if cfg!(unix) {
        File::open(path).and_then(|d| d.sync_all()).map_err(at(path))?;
    }
    Ok(())
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn name_of(time: i64) -> String {
    format!("beam-{}", stamp(time))
}

/// `20261224T020000Z`
fn stamp(time: i64) -> String {
    let (year, month, day) = civil(time.div_euclid(DAY));
    let s = time.rem_euclid(DAY);
    format!("{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// The time in the name of a backup; `None` for any other name.
fn time_of(name: &str) -> Option<i64> {
    let digits = name.strip_prefix("beam-").filter(|s| s.len() == 16 && s.is_ascii())?;
    let part = |r: std::ops::Range<usize>| digits[r].parse::<i64>().ok();
    let (y, m, d) = (part(0..4)?, part(4..6)?, part(6..8)?);
    // The days before a year and month, then the check that the name is exactly this time's.
    let days = (y - 1970) * 365 + (y - 1969).div_euclid(4) - (y - 1901).div_euclid(100) + (y - 1601).div_euclid(400);
    let leap = i64::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334].get(usize::try_from(m - 1).ok()?)? + if m > 2 { leap } else { 0 };
    let time = (days + before + d - 1) * DAY + part(9..11)? * 3600 + part(11..13)? * 60 + part(13..15)?;
    (name_of(time) == name).then_some(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(name: &str) -> i64 {
        time_of(&format!("beam-{name}Z")).unwrap_or_else(|| panic!("{name}"))
    }

    #[test]
    fn names_are_times_and_nothing_else_is_a_name() {
        assert_eq!(time("19700101T000000"), 0);
        assert_eq!(time("20261224T020000"), 1_798_077_600);
        for day in (0..60_000).chain([-1]) {
            assert_eq!(time_of(&name_of(day * DAY + 4711)), Some(day * DAY + 4711));
        }
        for bad in [
            "beam-20260230T020000Z",
            "beam-20261301T020000Z",
            "beam-20260101T250000Z",
            "beam-20261224T020000Z2",
            "beam-",
            "beam-20261224x020000Z",
            "beam-äää261224T0Z",
            "x",
        ] {
            assert_eq!(time_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn thirty_days_and_twelve_months_are_kept() {
        // One backup every night for two years.
        let last = time("20261224T020000");
        let all: Vec<i64> = (0..730).map(|n| last - n * DAY).collect();
        let gone = to_delete(&all, 30, 12);
        let kept: Vec<String> = all.iter().filter(|t| !gone.contains(t)).map(|t| stamp(*t)[..8].to_string()).collect();
        assert_eq!(kept.len(), 30 + 10, "{kept:?}"); // December and November are among the 30 days.
        assert_eq!((kept[0].as_str(), kept[29].as_str()), ("20261224", "20261125"));
        assert_eq!(kept[30..], ["20261031", "20260930", "20260831", "20260731", "20260630", "20260531", "20260430", "20260331", "20260228", "20260131"]);
        // Nothing more goes when nothing new comes: a server that was off for a year keeps its backups.
        let rest: Vec<i64> = all.iter().copied().filter(|t| !gone.contains(t)).collect();
        assert_eq!(to_delete(&rest, 30, 12), [] as [i64; 0]);
    }

    #[test]
    fn several_backups_of_the_last_two_days_all_stay() {
        let last = time("20261224T180000");
        let hourly: Vec<i64> = (0..100).map(|h| last - h * 3600).collect();
        let gone = to_delete(&hourly, 30, 12);
        assert!(gone.iter().all(|t| last - t > KEEP_ALL));
        // Of the third day back only the last one is left, and of the days before.
        assert_eq!(hourly.len() - gone.len(), 49 + 2);
        assert_eq!(to_delete(&[], 30, 12), [] as [i64; 0]);
    }

    #[test]
    fn a_backup_is_due_once_a_day_and_after_a_day_off() {
        let at_two = 2 * 60;
        let now = time("20261224T100000");
        assert!(is_due(now, at_two, &[]));
        assert!(!is_due(now, at_two, &[time("20261224T020001")]));
        assert!(is_due(now, at_two, &[time("20261223T020001")]));
        assert!(!is_due(time("20261224T015900"), at_two, &[time("20261223T020001")]));
        // A wrong clock once wrote one for 2099.
        assert!(is_due(now, at_two, &[time("20990101T020000")]));
    }

    #[test]
    fn a_backup_leaves_room_on_the_disk() {
        assert!(check_space(10 << 20, 200 << 20).is_ok());
        let e = check_space(150 << 20, 200 << 20).unwrap_err();
        assert!(e.contains("200 MB free"), "{e}");
        assert!(check_space(u64::MAX, u64::MAX - 1).is_err());
    }

    #[test]
    fn a_model_name_is_never_a_path() {
        let stem = |id: &str, name: &str| file_stem(&ModelInfo { id: id.into(), name: name.into(), created: 0, created_by: String::new() });
        assert_eq!(stem("m-1", "Insurance 2.0").unwrap(), "m-1 Insurance 2_0");
        assert_eq!(stem("m-1", "../../etc/passwd").unwrap(), "m-1 ______etc_passwd");
        assert_eq!(stem("m-1", "C:\\x|*?\"<>\n\0\u{202e}").unwrap(), format!("m-1 C__x{}", "_".repeat(9)));
        assert_eq!(stem("m-1", "CON").unwrap(), "m-1 CON");
        assert_eq!(stem("m-1", " ").unwrap(), "m-1");
        assert_eq!(stem("m-1", &"ü".repeat(500)).unwrap().len(), 4 + 80);
        for id in ["", "../x", "a/b", "a b", "."] {
            assert!(stem(id, "x").is_err(), "{id}");
        }
    }
}
