//! One SQLite database in WAL mode (decision D7): `<data_dir>/beam.db`.
//!
//! Migrations are forward-only and numbered by `PRAGMA user_version`. Before an existing
//! database is migrated, it is copied with `VACUUM INTO` to `beam.db.v<n>-<time>.bak`; a database
//! newer than this server is refused (a downgrade means restoring that backup).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use archimate_core::edit::{Command, LoggedTransaction, Op, TxKind};
use archimate_core::sync::Role;
use rusqlite::{params, Connection, OptionalExtension};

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
];

pub struct SqliteStore {
    conn: Arc<Mutex<Connection>>,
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
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(backend)?;
        migrate(&conn, path, migrations)?;
        Ok(SqliteStore { conn: Arc::new(Mutex::new(conn)) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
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
        let target = backup.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{target}'")).map_err(backend)?;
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
    Ok(User { id: row.get(0)?, username: row.get(1)?, name: row.get(2)?, admin: row.get::<_, i64>(3)? != 0, created: row.get(4)?, password_hash: row.get(5)? })
}

fn model_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelInfo> {
    Ok(ModelInfo { id: row.get(0)?, name: row.get(1)?, created: row.get(2)?, created_by: row.get(3)? })
}

const USER_COLUMNS: &str = "id, username, name, admin, created, password_hash";
const MODEL_COLUMNS: &str = "id, name, created, created_by";

impl Store for SqliteStore {
    fn ping(&self) -> Result<()> {
        let conn = self.conn();
        conn.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").map_err(backend)
    }

    fn create_user(&self, user: &User) -> Result<()> {
        let conn = self.conn();
        let done = conn.execute(
            "INSERT INTO users (id, username, name, admin, created, password_hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING",
            params![user.id, user.username, user.name, user.admin as i64, user.created, user.password_hash],
        );
        match done.map_err(backend)? {
            0 => Err(StoreError::Exists(user.username.clone())),
            _ => Ok(()),
        }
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

    fn create_model(&self, model: &ModelInfo, owner: &str, file: &[u8]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(backend)?;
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
        tx.commit().map_err(backend)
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

    fn set_grant(&self, model: &str, user: &str, role: Option<Role>) -> Result<()> {
        let conn = self.conn();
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
    }

    fn append(&self, model: &str, tx: &LoggedTransaction) -> Result<()> {
        let conn = self.conn();
        let last: Option<i64> = conn.query_row("SELECT MAX(version) FROM transactions WHERE model = ?1", [model], |r| r.get(0)).map_err(backend)?;
        if let Some(last) = last {
            if tx.seq != last as u64 + 1 {
                return Err(StoreError::Backend(format!("transaction {} does not follow {last}", tx.seq)));
            }
        }
        let command = tx.command.as_ref().map(serde_json::to_string).transpose().map_err(backend)?;
        conn.execute(
            "INSERT INTO transactions (model, version, tx, author, time, label, kind, undo_of, ids, command, ops, inverse)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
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
            ],
        )
        .map_err(backend)?;
        Ok(())
    }

    fn transactions_after(&self, model: &str, version: u64) -> Result<Vec<LoggedTransaction>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare(
                "SELECT version, tx, author, time, label, kind, undo_of, ids, command, ops, inverse
                 FROM transactions WHERE model = ?1 AND version > ?2 ORDER BY version",
            )
            .map_err(backend)?;
        type Row = (i64, String, String, i64, String, String, Option<i64>, String, Option<String>, String, String);
        let rows = stmt
            .query_map(params![model, version as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?))
            })
            .map_err(backend)?;
        let rows: Vec<Row> = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(backend)?;
        rows.into_iter()
            .map(|(seq, id, author, time, label, kind, of, ids, command, ops, inverse)| {
                let command: Option<Box<Command>> = command.map(|c| serde_json::from_str(&c)).transpose().map_err(backend)?;
                // The mark "restored in version N" (24c) needs no column: the command names the version.
                let restores = match command.as_deref() {
                    Some(Command::Restore { reverts, .. }) => Some(*reverts),
                    _ => None,
                };
                Ok(LoggedTransaction {
                    seq: seq as u64,
                    id,
                    time,
                    author,
                    label,
                    kind: parse_kind(&kind)?,
                    command,
                    of: of.map(|v| v as u64),
                    restores,
                    ids: ids.parse().map_err(backend)?,
                    ops: serde_json::from_str(&ops).map_err(backend)?,
                    inverse: Arc::new(serde_json::from_str::<Vec<Op>>(&inverse).map_err(backend)?),
                })
            })
            .collect()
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
}
