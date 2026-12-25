//! One SQLite database in WAL mode (decision D7): `<data_dir>/beam.db`.
//!
//! Migrations are forward-only and numbered by `PRAGMA user_version`. Before an existing
//! database is migrated, it is copied with `VACUUM INTO` to `beam.db.v<n>-<time>.bak`; a database
//! newer than this server is refused (a downgrade means restoring that backup).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use archimate_core::edit::{Command, LoggedTransaction, Op, TxKind};
use archimate_core::sync::Role;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

use super::*;

/// The schema, one entry per version: `MIGRATIONS[n]` takes the database from version n to n + 1.
pub const MIGRATIONS: &[&str] = &[
    // 1: accounts, models, grants, the transaction log, snapshots.
    "CREATE TABLE users (
        id TEXT PRIMARY KEY,
        username TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        admin INTEGER NOT NULL DEFAULT 0,
        created INTEGER NOT NULL,
        password_hash TEXT
    );
    CREATE TABLE models (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        created INTEGER NOT NULL,
        created_by TEXT NOT NULL
    );
    CREATE TABLE grants (
        model TEXT NOT NULL REFERENCES models(id) ON DELETE CASCADE,
        user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        role TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
        PRIMARY KEY (model, user)
    );
    CREATE INDEX grants_by_user ON grants(user);
    CREATE TABLE transactions (
        model TEXT NOT NULL REFERENCES models(id) ON DELETE CASCADE,
        version INTEGER NOT NULL,
        tx TEXT NOT NULL,
        author TEXT NOT NULL,
        time INTEGER NOT NULL,
        label TEXT NOT NULL,
        kind TEXT NOT NULL,
        undo_of INTEGER,
        ids TEXT NOT NULL,
        command TEXT,
        ops TEXT NOT NULL,
        inverse TEXT NOT NULL,
        PRIMARY KEY (model, version)
    );
    CREATE TABLE snapshots (
        model TEXT NOT NULL REFERENCES models(id) ON DELETE CASCADE,
        version INTEGER NOT NULL,
        created INTEGER NOT NULL,
        file BLOB NOT NULL,
        PRIMARY KEY (model, version)
    );",
    // 2 (0.3.0): disabled accounts, the last sign-in, deleted accounts, invite links.
    "ALTER TABLE users ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE users ADD COLUMN last_sign_in INTEGER;
    CREATE TABLE former_users (
        id TEXT PRIMARY KEY,
        number INTEGER NOT NULL UNIQUE
    );
    CREATE TABLE invites (
        id TEXT PRIMARY KEY,
        model TEXT NOT NULL REFERENCES models(id) ON DELETE CASCADE,
        role TEXT NOT NULL CHECK (role IN ('editor', 'viewer')),
        token_hash TEXT NOT NULL UNIQUE,
        created INTEGER NOT NULL,
        created_by TEXT NOT NULL,
        expires INTEGER NOT NULL,
        once INTEGER NOT NULL,
        uses INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX invites_by_model ON invites(model);",
    // 3 (0.5.0): personal access tokens; `scopes` is separated by spaces.
    "CREATE TABLE tokens (
        id TEXT PRIMARY KEY,
        user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        scopes TEXT NOT NULL,
        token_hash TEXT NOT NULL UNIQUE,
        created INTEGER NOT NULL,
        expires INTEGER NOT NULL,
        last_used INTEGER
    );
    CREATE INDEX tokens_by_user ON tokens(user);",
    // 4 (0.5.0): what belongs to a transaction that came over /api/v1 (`ApiRequest` as JSON).
    "ALTER TABLE transactions ADD COLUMN request TEXT;
    CREATE UNIQUE INDEX transactions_by_request ON transactions(model, tx) WHERE request IS NOT NULL;",
    // 5 (0.5.0): the audit log. No foreign keys: it outlives users and models. The triggers are for whoever
    // changes this server: entries are never changed, and none is deleted in its first 30 days.
    "CREATE TABLE audit (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        time INTEGER NOT NULL,
        event TEXT NOT NULL,
        actor TEXT,
        user TEXT,
        model TEXT,
        detail TEXT NOT NULL
    );
    CREATE INDEX audit_by_time ON audit(time);
    CREATE TRIGGER audit_never_changes BEFORE UPDATE ON audit
        BEGIN SELECT RAISE(ABORT, 'the audit log is only added to'); END;
    CREATE TRIGGER audit_stays BEFORE DELETE ON audit WHEN OLD.time > (unixepoch() - 30 * 86400) * 1000
        BEGIN SELECT RAISE(ABORT, 'the audit log is only added to'); END;",
];

/// The schema version that brought the audit log.
const AUDIT_SCHEMA: usize = 5;
/// Entries deleted under one lock.
const EXPIRE: usize = 1000;

/// How long a connection waits for another one's lock.
const BUSY: std::time::Duration = std::time::Duration::from_secs(5);

pub struct SqliteStore {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

impl SqliteStore {
    /// Open (or create) `<dir>/beam.db` and bring it to the current schema.
    pub fn open(dir: &Path) -> Result<SqliteStore> {
        std::fs::create_dir_all(dir).map_err(backend)?;
        Self::open_file(&dir.join("beam.db"), MIGRATIONS)
    }

    /// Open `path` with a given migration list (tests add a migration to check the backup).
    pub fn open_file(path: &Path, migrations: &[&str]) -> Result<SqliteStore> {
        let conn = Connection::open(path).map_err(backend)?;
        conn.pragma_update(None, "journal_mode", "WAL").map_err(backend)?;
        conn.pragma_update(None, "synchronous", "FULL").map_err(backend)?;
        conn.pragma_update(None, "foreign_keys", "ON").map_err(backend)?;
        // What is deleted or replaced in a page is overwritten, where that costs no extra write.
        conn.pragma_update(None, "secure_delete", "FAST").map_err(backend)?;
        conn.busy_timeout(BUSY).map_err(backend)?;
        migrate(&conn, path, migrations)?;
        Ok(SqliteStore { conn: Arc::new(Mutex::new(conn)), path: path.into() })
    }

    /// A database that is only looked at (a backup, story 72): nothing is written or migrated, so it
    /// can have an older schema; a newer one is refused.
    pub fn open_read_only(path: &Path) -> Result<SqliteStore> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(backend)?;
        conn.busy_timeout(BUSY).map_err(backend)?;
        let schema = schema_version(&conn)?;
        if schema > MIGRATIONS.len() {
            return Err(StoreError::Backend(format!("the database has schema version {schema}, newer than this server ({})", MIGRATIONS.len())));
        }
        Ok(SqliteStore { conn: Arc::new(Mutex::new(conn)), path: path.into() })
    }

    pub fn schema(&self) -> Result<usize> {
        schema_version(&self.conn())
    }

    /// What SQLite finds wrong with the database (pages, indexes, foreign keys); empty: nothing.
    pub fn check(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("PRAGMA integrity_check(20)").map_err(backend)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(backend)?;
        let mut found = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)?;
        found.retain(|line| line != "ok");
        let mut stmt = conn.prepare("SELECT \"table\", COUNT(*) FROM pragma_foreign_key_check GROUP BY 1").map_err(backend)?;
        let rows = stmt
            .query_map([], |r| Ok(format!("{} rows of {} refer to something that is missing", r.get::<_, i64>(1)?, r.get::<_, String>(0)?)))
            .map_err(backend)?;
        for row in rows {
            found.push(row.map_err(backend)?);
        }
        Ok(found)
    }

    /// The version a model is at: its last transaction or snapshot.
    pub fn version(&self, model: &str) -> Result<u64> {
        let sql = "SELECT MAX(COALESCE((SELECT MAX(version) FROM transactions WHERE model = ?1), 0),
                              COALESCE((SELECT MAX(version) FROM snapshots WHERE model = ?1), 0))";
        self.conn().query_row(sql, [model], |r| r.get::<_, i64>(0)).map(|v| v as u64).map_err(backend)
    }

    /// Give the transactions with `seq` > `version`, oldest first, to `f` one by one, so that a long
    /// history need not fit into memory.
    pub fn each_transaction(&self, model: &str, version: u64, f: impl FnMut(LoggedTransaction) -> Result<()>) -> Result<()> {
        self.read_transactions(model, version, usize::MAX, f)
    }

    fn read_transactions(&self, model: &str, version: u64, limit: usize, mut f: impl FnMut(LoggedTransaction) -> Result<()>) -> Result<()> {
        // SQLite's integers have a sign; no log is that long.
        let (version, limit) = (i64::try_from(version).unwrap_or(i64::MAX), i64::try_from(limit).unwrap_or(i64::MAX));
        let conn = self.conn();
        let mut stmt = conn
            .prepare(
                "SELECT version, tx, author, time, label, kind, undo_of, ids, command, ops, inverse
                 FROM transactions WHERE model = ?1 AND version > ?2 ORDER BY version LIMIT ?3",
            )
            .map_err(backend)?;
        let mut rows = stmt.query(params![model, version, limit]).map_err(backend)?;
        while let Some(row) = rows.next().map_err(backend)? {
            f(transaction_from_row(row)?)?;
        }
        Ok(())
    }

    /// `f` and its audit entries in one transaction: both are stored or neither.
    fn change<T>(&self, audit: &[AuditEntry], f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(backend)?;
        let out = f(&tx)?;
        add_audit(&tx, audit)?;
        tx.commit().map_err(backend)?;
        Ok(out)
    }

    /// A connection of its own for reading what can be long: in WAL mode a reader holds up nobody.
    fn reader(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(backend)?;
        conn.busy_timeout(BUSY).map_err(backend)?;
        Ok(conn)
    }

    /// Empty the write-ahead log, which still has what was just deleted. Does not wait: when somebody reads
    /// (a backup, Litestream), the log is written over later, as always.
    fn empty_wal(&self) {
        let conn = self.conn();
        conn.busy_timeout(std::time::Duration::ZERO).ok();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).ok();
        conn.busy_timeout(BUSY).ok();
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn add_audit(conn: &Connection, entries: &[AuditEntry]) -> Result<()> {
    for e in entries {
        let detail = serde_json::to_string(&e.detail).map_err(backend)?;
        conn.prepare_cached("INSERT INTO audit (time, event, actor, user, model, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")
            .and_then(|mut s| s.execute(params![e.time, e.event.name(), e.actor, e.user, e.model, detail]))
            .map_err(backend)?;
    }
    Ok(())
}

/// Add to the audit log of the database `path`, which a server may be using (the commands of `backup`).
/// `false`: the database is from before there was one.
pub fn audit_in(path: &Path, entries: &[AuditEntry]) -> Result<bool> {
    let conn = open_existing(path)?;
    if schema_version(&conn)? < AUDIT_SCHEMA {
        return Ok(false);
    }
    conn.pragma_update(None, "synchronous", "FULL").map_err(backend)?;
    add_audit(&conn, entries)?;
    Ok(true)
}

/// Delete the row of the user `id` and what goes with it; `false`: there is none.
fn delete_account(conn: &Connection, id: &str) -> Result<bool> {
    // The user's grants and tokens go with the row (foreign keys).
    if conn.execute("DELETE FROM users WHERE id = ?1", [id]).map_err(backend)? == 0 {
        return Ok(false);
    }
    conn.execute("DELETE FROM invites WHERE created_by = ?1", [id]).map_err(backend)?;
    Ok(true)
}

/// Make `id` a former user, with the number `wanted` unless somebody has it; the number.
fn add_former(conn: &Connection, id: &str, wanted: Option<u64>) -> Result<u64> {
    let number = conn.query_row(
        "INSERT INTO former_users (id, number)
         SELECT ?1, CASE WHEN ?2 IS NULL OR EXISTS (SELECT 1 FROM former_users WHERE number = ?2)
                    THEN (SELECT COALESCE(MAX(number), 0) + 1 FROM former_users) ELSE ?2 END
         RETURNING number",
        params![id, wanted.map(|n| n as i64)],
        |r| r.get::<_, i64>(0),
    );
    number.map(|n| n as u64).map_err(backend)
}

/// Delete from the database `path`, which was put back from a backup, whoever is in `former` (id, n of
/// "former user #n"), each with the same number. Returns the ones it still had.
pub fn delete_again(path: &Path, former: &[(String, u64)]) -> Result<Vec<(String, u64)>> {
    let mut conn = open_existing(path)?;
    for (pragma, value) in [("foreign_keys", "ON"), ("secure_delete", "ON"), ("synchronous", "FULL")] {
        conn.pragma_update(None, pragma, value).map_err(backend)?;
    }
    let tx = conn.transaction().map_err(backend)?;
    let mut deleted = Vec::new();
    for (id, number) in former {
        if tx.query_row("SELECT EXISTS (SELECT 1 FROM former_users WHERE id = ?1)", [id], |r| r.get(0)).map_err(backend)? {
            continue;
        }
        // Also for an account made after the backup: its number is not given to somebody else.
        let number = add_former(&tx, id, Some(*number))?;
        if delete_account(&tx, id)? {
            deleted.push((id.clone(), number));
        }
    }
    if schema_version(&tx)? >= AUDIT_SCHEMA {
        let entry = |(id, _): &(String, u64)| AuditEntry::now(Event::UserDeleted, None).user(id).with("by", "restore");
        add_audit(&tx, &deleted.iter().map(entry).collect::<Vec<_>>())?;
    }
    tx.commit().map_err(backend)?;
    Ok(deleted)
}

fn audit_from_row(r: &rusqlite::Row<'_>) -> Result<AuditRecord> {
    let event: String = r.get(2).map_err(backend)?;
    let detail: String = r.get(6).map_err(backend)?;
    Ok(AuditRecord {
        seq: r.get::<_, i64>(0).map_err(backend)? as u64,
        entry: AuditEntry {
            time: r.get(1).map_err(backend)?,
            event: Event::parse(&event).ok_or_else(|| StoreError::Backend(format!("unknown event '{event}'")))?,
            actor: r.get(3).map_err(backend)?,
            user: r.get(4).map_err(backend)?,
            model: r.get(5).map_err(backend)?,
            detail: serde_json::from_str(&detail).map_err(backend)?,
        },
    })
}

/// Copy the database `path` to `target` as it is at one moment, while others read and write it. An
/// own connection: `VACUUM INTO` only reads, and in WAL mode a reader does not hold up a writer. The
/// copy has no trace of what was deleted. `target` must be missing or empty.
pub fn copy_database(path: &Path, target: &Path) -> Result<()> {
    vacuum_into(&open_existing(path)?, target)
}

/// Does another program (a server, Litestream) have the database open? Asks SQLite for the only
/// access to it; an error when the file is no readable database.
pub fn is_in_use(path: &Path) -> Result<bool> {
    let conn = open_existing(path)?;
    conn.busy_timeout(std::time::Duration::from_millis(500)).map_err(backend)?;
    match conn.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; ROLLBACK;") {
        Ok(()) => Ok(false),
        Err(e) if matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)) => Ok(true),
        Err(e) => Err(backend(e)),
    }
}

fn open_existing(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(backend)?;
    conn.busy_timeout(BUSY).map_err(backend)?;
    Ok(conn)
}

fn vacuum_into(conn: &Connection, target: &Path) -> Result<()> {
    let target = target.to_str().ok_or_else(|| StoreError::Backend(format!("{}: the path is not valid Unicode", target.display())))?;
    conn.execute("VACUUM INTO ?1", [target]).map_err(backend)?;
    Ok(())
}

/// The database's schema version.
pub fn schema_version(conn: &Connection) -> Result<usize> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(backend)?;
    Ok(v as usize)
}

fn migrate(conn: &Connection, path: &Path, migrations: &[&str]) -> Result<()> {
    let current = schema_version(conn)?;
    if current > migrations.len() {
        return Err(StoreError::Backend(format!(
            "{} has schema version {current}, newer than this server ({}); restore the backup made before the upgrade or run the newer server",
            path.display(),
            migrations.len()
        )));
    }
    if current == migrations.len() {
        return Ok(());
    }
    if current > 0 {
        let backup = backup_path(path, current);
        vacuum_into(conn, &backup)?;
        tracing::info!(backup = %backup.display(), from = current, to = migrations.len(), "database backed up before migrating");
    }
    for (n, sql) in migrations.iter().enumerate().skip(current) {
        let tx = conn.unchecked_transaction().map_err(backend)?;
        tx.execute_batch(sql).map_err(|e| StoreError::Backend(format!("migration {}: {e}", n + 1)))?;
        tx.pragma_update(None, "user_version", (n + 1) as i64).map_err(backend)?;
        tx.commit().map_err(backend)?;
    }
    Ok(())
}

fn backup_path(path: &Path, version: usize) -> PathBuf {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let name = format!("{}.v{version}-{time}.bak", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "beam.db".into()));
    path.with_file_name(name)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn kind_name(kind: TxKind) -> &'static str {
    match kind {
        TxKind::Do => "do",
        TxKind::Undo => "undo",
        TxKind::Redo => "redo",
        TxKind::Replace => "replace",
    }
}

fn parse_kind(text: &str) -> Result<TxKind> {
    match text {
        "do" => Ok(TxKind::Do),
        "undo" => Ok(TxKind::Undo),
        "redo" => Ok(TxKind::Redo),
        "replace" => Ok(TxKind::Replace),
        _ => Err(StoreError::Backend(format!("unknown transaction kind '{text}'"))),
    }
}

fn user_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: row.get(0)?,
        username: row.get(1)?,
        name: row.get(2)?,
        admin: row.get(3)?,
        created: row.get(4)?,
        password_hash: row.get(5)?,
        disabled: row.get(6)?,
        last_sign_in: row.get(7)?,
    })
}

/// A row of `read_transactions`' query.
fn transaction_from_row(r: &rusqlite::Row<'_>) -> Result<LoggedTransaction> {
    let text = |i: usize| r.get::<_, String>(i).map_err(backend);
    let command: Option<Box<Command>> = r.get::<_, Option<String>>(8).map_err(backend)?.map(|c| serde_json::from_str(&c)).transpose().map_err(backend)?;
    // The mark "restored in version N" (24c) needs no column: the command names the version.
    let restores = match command.as_deref() {
        Some(Command::Restore { reverts, .. }) => Some(*reverts),
        _ => None,
    };
    Ok(LoggedTransaction {
        seq: r.get::<_, i64>(0).map_err(backend)? as u64,
        id: text(1)?,
        time: r.get(3).map_err(backend)?,
        author: text(2)?,
        label: text(4)?,
        kind: parse_kind(&text(5)?)?,
        command,
        of: r.get::<_, Option<i64>>(6).map_err(backend)?.map(|v| v as u64),
        restores,
        ids: text(7)?.parse().map_err(backend)?,
        ops: serde_json::from_str(&text(9)?).map_err(backend)?,
        inverse: Arc::new(serde_json::from_str::<Vec<Op>>(&text(10)?).map_err(backend)?),
    })
}

/// An invite and its role as stored (`parse_role` can fail, a row function cannot say so).
fn invite_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(Invite, String)> {
    let invite = Invite {
        id: row.get(0)?,
        model: row.get(1)?,
        role: Role::Viewer,
        token_hash: row.get(3)?,
        created: row.get(4)?,
        created_by: row.get(5)?,
        expires: row.get(6)?,
        once: row.get(7)?,
        uses: row.get::<_, i64>(8)? as u64,
    };
    Ok((invite, row.get(2)?))
}

fn with_role((invite, role): (Invite, String)) -> Result<Invite> {
    Ok(Invite { role: parse_role(&role)?, ..invite })
}

/// A token and its scopes as stored (as for an invite's role).
fn token_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(AccessToken, String)> {
    let token = AccessToken {
        id: row.get(0)?,
        user: row.get(1)?,
        name: row.get(2)?,
        scopes: Vec::new(),
        token_hash: row.get(4)?,
        created: row.get(5)?,
        expires: row.get(6)?,
        last_used: row.get(7)?,
    };
    Ok((token, row.get(3)?))
}

fn with_scopes((token, scopes): (AccessToken, String)) -> Result<AccessToken> {
    let scopes = scopes.split_whitespace().map(|s| match s {
        "model:read" => Ok(Scope::Read),
        "model:write" => Ok(Scope::Write),
        _ => Err(StoreError::Backend(format!("unknown scope '{s}'"))),
    });
    Ok(AccessToken { scopes: scopes.collect::<Result<_>>()?, ..token })
}

fn scope_name(scope: &Scope) -> &'static str {
    match scope {
        Scope::Read => "model:read",
        Scope::Write => "model:write",
    }
}

fn model_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelInfo> {
    Ok(ModelInfo { id: row.get(0)?, name: row.get(1)?, created: row.get(2)?, created_by: row.get(3)? })
}

const USER_COLUMNS: &str = "id, username, name, admin, created, password_hash, disabled, last_sign_in";
const INVITE_COLUMNS: &str = "id, model, role, token_hash, created, created_by, expires, once, uses";
const TOKEN_COLUMNS: &str = "id, user, name, scopes, token_hash, created, expires, last_used";
const MODEL_COLUMNS: &str = "id, name, created, created_by";

impl Store for SqliteStore {
    fn ping(&self) -> Result<()> {
        let conn = self.conn();
        conn.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").map_err(backend)
    }

    fn create_user(&self, user: &User, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |conn| {
        let done = conn.execute(
            "INSERT INTO users (id, username, name, admin, created, password_hash, disabled, last_sign_in) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT DO NOTHING",
            params![user.id, user.username, user.name, user.admin, user.created, user.password_hash, user.disabled, user.last_sign_in],
        );
        match done.map_err(backend)? {
            0 => Err(StoreError::Exists(user.username.clone())),
            _ => Ok(()),
        }
        })
    }

    fn user_by_name(&self, username: &str) -> Result<Option<User>> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {USER_COLUMNS} FROM users WHERE username = ?1"), [username], user_from_row).optional().map_err(backend)
    }

    fn user_by_id(&self, id: &str) -> Result<Option<User>> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1"), [id], user_from_row).optional().map_err(backend)
    }

    fn users(&self) -> Result<Vec<User>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {USER_COLUMNS} FROM users ORDER BY created, username")).map_err(backend)?;
        let rows = stmt.query_map([], user_from_row).map_err(backend)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)
    }

    fn update_user(&self, id: &str, change: &UserChange, audit: &[AuditEntry]) -> Result<User> {
        self.change(audit, |conn| {
            conn.query_row(
                &format!(
                    "UPDATE users SET name = COALESCE(?2, name), admin = COALESCE(?3, admin), disabled = COALESCE(?4, disabled),
                 password_hash = COALESCE(?5, password_hash), last_sign_in = COALESCE(?6, last_sign_in) WHERE id = ?1 RETURNING {USER_COLUMNS}"
                ),
                params![id, change.name, change.admin, change.disabled, change.password_hash, change.last_sign_in],
                user_from_row,
            )
            .optional()
            .map_err(backend)?
            .ok_or_else(|| StoreError::NotFound(id.into()))
        })
    }

    fn delete_user(&self, id: &str, audit: &[AuditEntry]) -> Result<u64> {
        // Freed pages, too: the name shall not stay readable in the file.
        self.conn().pragma_update(None, "secure_delete", "ON").map_err(backend)?;
        let number = self.change(audit, |tx| match delete_account(tx, id)? {
            true => add_former(tx, id, None),
            false => Err(StoreError::NotFound(id.into())),
        });
        self.conn().pragma_update(None, "secure_delete", "FAST").ok();
        if number.is_ok() {
            self.empty_wal();
        }
        number
    }

    fn former_users(&self) -> Result<Vec<(String, u64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, number FROM former_users ORDER BY number").map_err(backend)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64))).map_err(backend)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)
    }

    fn create_model(&self, model: &ModelInfo, owner: &str, file: &[u8], audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |tx| {
            let inserted = tx
                .execute(
                    "INSERT INTO models (id, name, created, created_by) VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
                    params![model.id, model.name, model.created, model.created_by],
                )
                .map_err(backend)?;
            if inserted == 0 {
                return Err(StoreError::Exists(model.id.clone()));
            }
            tx.execute("INSERT INTO grants (model, user, role) VALUES (?1, ?2, 'owner')", params![model.id, owner]).map_err(backend)?;
            tx.execute("INSERT INTO snapshots (model, version, created, file) VALUES (?1, 0, ?2, ?3)", params![model.id, now_ms(), file]).map_err(backend)?;
            Ok(())
        })
    }

    fn model(&self, id: &str) -> Result<Option<ModelInfo>> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {MODEL_COLUMNS} FROM models WHERE id = ?1"), [id], model_from_row).optional().map_err(backend)
    }

    fn models(&self) -> Result<Vec<ModelInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {MODEL_COLUMNS} FROM models ORDER BY created, id")).map_err(backend)?;
        let rows = stmt.query_map([], model_from_row).map_err(backend)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)
    }

    fn rename_model(&self, id: &str, name: &str) -> Result<()> {
        let conn = self.conn();
        match conn.execute("UPDATE models SET name = ?2 WHERE id = ?1", params![id, name]).map_err(backend)? {
            0 => Err(StoreError::NotFound(id.into())),
            _ => Ok(()),
        }
    }

    fn grants(&self, model: &str) -> Result<Vec<(String, Role)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT user, role FROM grants WHERE model = ?1 ORDER BY user").map_err(backend)?;
        let rows = stmt.query_map([model], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(backend)?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)?;
        rows.into_iter().map(|(u, r)| Ok((u, parse_role(&r)?))).collect()
    }

    fn grants_of(&self, user: &str) -> Result<Vec<(String, Role)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT model, role FROM grants WHERE user = ?1 ORDER BY model").map_err(backend)?;
        let rows = stmt.query_map([user], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(backend)?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)?;
        rows.into_iter().map(|(m, r)| Ok((m, parse_role(&r)?))).collect()
    }

    fn set_grant(&self, model: &str, user: &str, role: Option<Role>, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |conn| {
            match role {
                Some(role) => conn
                    .execute(
                        "INSERT INTO grants (model, user, role) VALUES (?1, ?2, ?3) ON CONFLICT (model, user) DO UPDATE SET role = excluded.role",
                        params![model, user, role_name(role)],
                    )
                    .map_err(backend)?,
                None => conn.execute("DELETE FROM grants WHERE model = ?1 AND user = ?2", params![model, user]).map_err(backend)?,
            };
            Ok(())
        })
    }

    fn create_invite(&self, i: &Invite, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |conn| {
            conn.execute(
                &format!("INSERT INTO invites ({INVITE_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
                params![i.id, i.model, role_name(i.role), i.token_hash, i.created, i.created_by, i.expires, i.once, i.uses as i64],
            )
            .map_err(backend)?;
            Ok(())
        })
    }

    fn invites(&self, model: &str) -> Result<Vec<Invite>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {INVITE_COLUMNS} FROM invites WHERE model = ?1 ORDER BY created, rowid")).map_err(backend)?;
        let rows = stmt.query_map([model], invite_from_row).map_err(backend)?;
        rows.map(|r| with_role(r.map_err(backend)?)).collect()
    }

    fn invite_by_token(&self, token_hash: &str) -> Result<Option<Invite>> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {INVITE_COLUMNS} FROM invites WHERE token_hash = ?1"), [token_hash], invite_from_row)
            .optional()
            .map_err(backend)?
            .map(with_role)
            .transpose()
    }

    fn delete_invite(&self, model: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |conn| match conn.execute("DELETE FROM invites WHERE model = ?1 AND id = ?2", params![model, id]).map_err(backend)? {
            0 => Err(StoreError::NotFound(id.into())),
            _ => Ok(()),
        })
    }

    fn use_invite(&self, id: &str, user: &str, audit: &[AuditEntry]) -> Result<bool> {
        used(self.change(audit, |tx| {
            if tx.execute("UPDATE invites SET uses = uses + 1 WHERE id = ?1 AND (once = 0 OR uses = 0)", [id]).map_err(backend)? == 0 {
                return Err(StoreError::NotFound(id.into()));
            }
            tx.execute(
                "INSERT INTO grants (model, user, role) SELECT model, ?2, role FROM invites WHERE id = ?1
             ON CONFLICT (model, user) DO UPDATE SET role = excluded.role",
                params![id, user],
            )
            .map_err(backend)?;
            Ok(())
        }))
    }

    fn create_token(&self, t: &AccessToken, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |conn| {
            let scopes = t.scopes.iter().map(scope_name).collect::<Vec<_>>().join(" ");
            conn.execute(
                &format!("INSERT INTO tokens ({TOKEN_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"),
                params![t.id, t.user, t.name, scopes, t.token_hash, t.created, t.expires, t.last_used],
            )
            .map_err(backend)?;
            Ok(())
        })
    }

    fn tokens(&self, user: &str) -> Result<Vec<AccessToken>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {TOKEN_COLUMNS} FROM tokens WHERE user = ?1 ORDER BY created, rowid")).map_err(backend)?;
        let rows = stmt.query_map([user], token_from_row).map_err(backend)?;
        rows.map(|r| with_scopes(r.map_err(backend)?)).collect()
    }

    fn token_by_hash(&self, token_hash: &str) -> Result<Option<AccessToken>> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {TOKEN_COLUMNS} FROM tokens WHERE token_hash = ?1"), [token_hash], token_from_row)
            .optional()
            .map_err(backend)?
            .map(with_scopes)
            .transpose()
    }

    fn touch_token(&self, id: &str, time: i64) -> Result<()> {
        self.conn().execute("UPDATE tokens SET last_used = ?2 WHERE id = ?1", params![id, time]).map_err(backend)?;
        Ok(())
    }

    fn delete_token(&self, user: &str, id: &str, audit: &[AuditEntry]) -> Result<()> {
        self.change(audit, |conn| match conn.execute("DELETE FROM tokens WHERE user = ?1 AND id = ?2", params![user, id]).map_err(backend)? {
            0 => Err(StoreError::NotFound(id.into())),
            _ => Ok(()),
        })
    }

    fn delete_tokens(&self, user: &str) -> Result<usize> {
        self.conn().execute("DELETE FROM tokens WHERE user = ?1", [user]).map_err(backend)
    }

    fn append_request(&self, model: &str, tx: &LoggedTransaction, request: Option<&ApiRequest>) -> Result<()> {
        let conn = self.conn();
        let last: Option<i64> = conn.query_row("SELECT MAX(version) FROM transactions WHERE model = ?1", [model], |r| r.get(0)).map_err(backend)?;
        if let Some(last) = last {
            if tx.seq != last as u64 + 1 {
                return Err(StoreError::Backend(format!("transaction {} does not follow {last}", tx.seq)));
            }
        }
        let command = tx.command.as_ref().map(serde_json::to_string).transpose().map_err(backend)?;
        conn.execute(
            "INSERT INTO transactions (model, version, tx, author, time, label, kind, undo_of, ids, command, ops, inverse, request)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                model,
                tx.seq as i64,
                tx.id,
                tx.author,
                tx.time,
                tx.label,
                kind_name(tx.kind),
                tx.of.map(|v| v as i64),
                tx.ids.to_string(),
                command,
                serde_json::to_string(&tx.ops).map_err(backend)?,
                serde_json::to_string(tx.inverse.as_ref()).map_err(backend)?,
                request.map(serde_json::to_string).transpose().map_err(backend)?,
            ],
        )
        .map_err(backend)?;
        Ok(())
    }

    fn answered(&self, model: &str, tx: &str) -> Result<Option<AnsweredRequest>> {
        let row = self
            .conn()
            .query_row("SELECT version, author, label, request FROM transactions WHERE model = ?1 AND tx = ?2 AND request IS NOT NULL", [model, tx], |r| {
                Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?))
            })
            .optional()
            .map_err(backend)?;
        row.map(|(version, author, label, request)| {
            Ok(AnsweredRequest { version: version as u64, author, label, request: serde_json::from_str(&request).map_err(backend)? })
        })
        .transpose()
    }

    fn transactions_after(&self, model: &str, version: u64) -> Result<Vec<LoggedTransaction>> {
        self.transactions_page(model, version, usize::MAX)
    }

    fn transactions_page(&self, model: &str, version: u64, limit: usize) -> Result<Vec<LoggedTransaction>> {
        let mut log = Vec::new();
        self.read_transactions(model, version, limit, |t| {
            log.push(t);
            Ok(())
        })?;
        Ok(log)
    }

    fn authors(&self, model: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT author FROM transactions WHERE model = ?1 ORDER BY author").map_err(backend)?;
        let rows = stmt.query_map([model], |r| r.get(0)).map_err(backend)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)
    }

    fn contributions(&self, model: &str, user: &str) -> Result<Vec<Contribution>> {
        let conn = self.reader()?;
        let mut stmt =
            conn.prepare("SELECT version, time, label, kind FROM transactions WHERE model = ?1 AND author = ?2 ORDER BY version").map_err(backend)?;
        let mut rows = stmt.query([model, user]).map_err(backend)?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().map_err(backend)? {
            out.push(Contribution {
                version: r.get::<_, i64>(0).map_err(backend)? as u64,
                time: r.get(1).map_err(backend)?,
                label: r.get(2).map_err(backend)?,
                kind: parse_kind(&r.get::<_, String>(3).map_err(backend)?)?,
            });
        }
        Ok(out)
    }

    fn put_snapshot(&self, model: &str, version: u64, file: &[u8]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(backend)?;
        tx.execute(
            "INSERT INTO snapshots (model, version, created, file) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (model, version) DO UPDATE SET file = excluded.file, created = excluded.created",
            params![model, version as i64, now_ms(), file],
        )
        .map_err(backend)?;
        let versions: Vec<u64> = {
            let mut stmt = tx.prepare("SELECT version FROM snapshots WHERE model = ?1").map_err(backend)?;
            let rows = stmt.query_map([model], |r| r.get::<_, i64>(0)).map_err(backend)?;
            rows.map(|v| v.map(|v| v as u64)).collect::<rusqlite::Result<Vec<_>>>().map_err(backend)?
        };
        for v in snapshots_to_drop(versions) {
            tx.execute("DELETE FROM snapshots WHERE model = ?1 AND version = ?2", params![model, v as i64]).map_err(backend)?;
        }
        tx.commit().map_err(backend)
    }

    fn latest_snapshot(&self, model: &str) -> Result<Option<Snapshot>> {
        let conn = self.conn();
        conn.query_row("SELECT version, file FROM snapshots WHERE model = ?1 ORDER BY version DESC LIMIT 1", [model], |r| {
            Ok(Snapshot { version: r.get::<_, i64>(0)? as u64, file: r.get(1)? })
        })
        .optional()
        .map_err(backend)
    }

    fn audit(&self, entries: &[AuditEntry]) -> Result<()> {
        self.change(entries, |_| Ok(()))
    }

    fn audit_log(&self, filter: &AuditFilter, limit: usize) -> Result<Vec<AuditRecord>> {
        // The search can go through the whole log.
        let conn = self.reader()?;
        let events: Vec<String> = filter.events.iter().map(|e| e.name()).collect();
        let events = (!events.is_empty()).then(|| serde_json::to_string(&events)).transpose().map_err(backend)?;
        let mut stmt = conn
            .prepare(
                "SELECT seq, time, event, actor, user, model, detail FROM audit
                 WHERE seq < ?1 AND (?2 IS NULL OR time >= ?2) AND (?3 IS NULL OR time < ?3)
                   AND (?4 IS NULL OR actor = ?4 OR user = ?4) AND (?5 IS NULL OR model = ?5)
                   AND (?6 IS NULL OR event IN (SELECT value FROM json_each(?6)))
                 ORDER BY seq DESC LIMIT ?7",
            )
            .map_err(backend)?;
        let number = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        let mut rows = stmt
            .query(params![number(filter.before.unwrap_or(u64::MAX)), filter.from, filter.to, filter.user, filter.model, events, number(limit as u64)])
            .map_err(backend)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(backend)? {
            out.push(audit_from_row(row)?);
        }
        Ok(out)
    }

    fn expire_audit(&self, before: i64) -> Result<bool> {
        let sql = "DELETE FROM audit WHERE seq IN (SELECT seq FROM audit WHERE time < ?1 ORDER BY time LIMIT ?2)";
        let gone = self.conn().execute(sql, params![before, EXPIRE as i64]).map_err(backend)?;
        Ok(gone == EXPIRE)
    }
}
