//! Configuration (backlog 69): a TOML file, then environment variables (`BEAM_<FIELD>` in upper
//! case) over it. Every variable can also be given as `BEAM_<FIELD>_FILE`, naming a file that
//! holds the value (Docker secrets): the file wins over the plain variable.
//!
//! The documented list is in `docs/operations/server.md`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Where models, users and the log are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreKind {
    /// Nothing survives a restart (tests, trying the server out).
    Memory,
    /// Plain files in `data_dir` (no C compiler needed to build).
    File,
    /// One SQLite database in `data_dir` (decision D7; the `sqlite` cargo feature).
    Sqlite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Text,
    Json,
}

/// The server's settings. Field names are the TOML keys; `BEAM_` + the name in upper case is
/// the environment variable.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Address and port to listen on.
    pub listen: String,
    /// Address and port for `/metrics` (Prometheus); none: there are no metrics. Not for the internet.
    pub metrics_listen: Option<String>,
    /// Folder for the store (database or files).
    pub data_dir: PathBuf,
    /// The built web app (`web/dist`); none: only the API is served.
    pub web_dir: Option<PathBuf>,
    pub store: StoreKind,
    /// Origins (`https://beam.example.com`) allowed to open the WebSocket and to send changing
    /// requests. Empty: the `Origin` must name the host the request was sent to (`Host` header).
    pub allowed_origins: Vec<String>,
    /// Behind a reverse proxy (Caddy): the client address is the last `X-Forwarded-For` entry.
    pub behind_proxy: bool,
    /// Log filter (`info`, `beam_server=debug,info`, …).
    pub log: String,
    pub log_format: LogFormat,
    /// The first administrator, created at start when no user has this name.
    pub admin_user: Option<String>,
    /// Their password; give it as `BEAM_ADMIN_PASSWORD_FILE`.
    pub admin_password: Option<String>,
    /// `true`: the session cookie is `__Host-beam` with `Secure` (HTTPS, or `http://localhost`).
    /// `false` (local development over plain HTTP from another host): a cookie `beam` without
    /// `Secure`.
    pub cookie_secure: bool,
    pub session_idle_minutes: u64,
    pub session_absolute_hours: u64,
    /// A snapshot of a model every this many transactions (and when its last user leaves).
    pub snapshot_every: u64,
    /// A model nobody has open is unloaded after this many seconds.
    pub idle_unload_seconds: u64,
    /// Largest WebSocket message from a client.
    pub max_message_bytes: usize,
    /// Largest `.archimate` upload.
    pub max_upload_bytes: usize,
    /// Largest model, unpacked (its XML and images): an upload above it is refused, a shared model that
    /// has grown to it takes only changes that make it smaller.
    pub max_model_bytes: usize,
    /// WebSocket connections one user may have open at the same time (tabs with a shared model).
    pub max_connections_per_user: usize,
    /// Commands (submit, undo, redo) per second and connection; more closes the connection.
    pub submits_per_second: u32,
    /// Presence updates relayed per second and connection; the rest is merged into the next one.
    pub presence_per_second: u32,
    /// Failed logins per minute and account, then refused for the rest of the minute.
    pub login_failures_per_minute: u32,
    /// Failed logins per minute and client address.
    pub login_failures_per_ip_per_minute: u32,
    /// Requests to `/api/v1` per minute and user, over all their access tokens.
    pub api_requests_per_minute: u32,
    /// Language models may work on the shared models over MCP, with an access token (`/mcp`).
    pub mcp: bool,
    /// Objects one change over MCP may add, change or remove.
    pub mcp_max_objects: usize,
    /// argon2id cost (OWASP minimum: 19 MiB, 2 iterations, 1 lane).
    pub argon2_memory_kib: u32,
    pub argon2_iterations: u32,
    pub argon2_parallelism: u32,
    /// How long the audit log keeps an entry (story 74).
    pub audit_keep_days: u32,
    /// Where backups go (story 72, needs the SQLite store); set: the server makes one every day.
    pub backup_dir: Option<PathBuf>,
    /// When the daily backup is due, `HH:MM` in UTC.
    pub backup_time: String,
    /// How many days, and how many months, keep their last backup.
    pub backup_keep_daily: usize,
    pub backup_keep_monthly: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            listen: "127.0.0.1:8080".into(),
            metrics_listen: None,
            data_dir: PathBuf::from("data"),
            web_dir: None,
            store: if cfg!(feature = "sqlite-system") { StoreKind::Sqlite } else { StoreKind::File },
            allowed_origins: Vec::new(),
            behind_proxy: false,
            log: "info".into(),
            log_format: LogFormat::Text,
            admin_user: None,
            admin_password: None,
            cookie_secure: true,
            session_idle_minutes: 30,
            session_absolute_hours: 12,
            snapshot_every: 200,
            idle_unload_seconds: 600,
            max_message_bytes: 8 << 20,
            max_upload_bytes: 64 << 20,
            max_model_bytes: 256 << 20,
            max_connections_per_user: 50,
            submits_per_second: 50,
            presence_per_second: 10,
            login_failures_per_minute: 5,
            login_failures_per_ip_per_minute: 20,
            api_requests_per_minute: 600,
            mcp: true,
            mcp_max_objects: beam_mcp::changes::MAX_OBJECTS,
            argon2_memory_kib: 19 * 1024,
            argon2_iterations: 2,
            argon2_parallelism: 1,
            audit_keep_days: 365,
            backup_dir: None,
            backup_time: "02:00".into(),
            backup_keep_daily: 30,
            backup_keep_monthly: 12,
        }
    }
}

/// OWASP's equivalent argon2id settings (memory in KiB, iterations), parallelism 1: any of them
/// or more is accepted.
const OWASP_ARGON2: [(u32, u32); 5] = [(47 * 1024, 1), (19 * 1024, 2), (12 * 1024, 3), (9 * 1024, 4), (7 * 1024, 5)];

impl Config {
    /// Read `file` (if any), then the environment through `env` (`std::env::var` in the binary).
    pub fn load(file: Option<&Path>, env: &dyn Fn(&str) -> Option<String>) -> Result<Config, String> {
        let mut config = match file {
            Some(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
                toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?
            }
            None => Config::default(),
        };
        config.apply_env(env)?;
        config.check()?;
        Ok(config)
    }

    fn apply_env(&mut self, env: &dyn Fn(&str) -> Option<String>) -> Result<(), String> {
        let get = |field: &str| -> Result<Option<String>, String> {
            let name = format!("BEAM_{}", field.to_ascii_uppercase());
            if let Some(path) = env(&format!("{name}_FILE")).filter(|p| !p.is_empty()) {
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}_FILE ({path}): {e}"))?;
                return Ok(Some(text.trim_end_matches(['\r', '\n']).to_string()));
            }
            Ok(env(&name))
        };
        fn parse<T: std::str::FromStr>(field: &str, value: &str) -> Result<T, String> {
            value.trim().parse().map_err(|_| format!("BEAM_{}: cannot read '{value}'", field.to_ascii_uppercase()))
        }
        fn flag(field: &str, value: &str) -> Result<bool, String> {
            match value.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => Ok(true),
                "0" | "false" | "no" | "off" => Ok(false),
                _ => Err(format!("BEAM_{}: expected true or false, got '{value}'", field.to_ascii_uppercase())),
            }
        }
        macro_rules! set {
            ($field:ident, $how:expr) => {
                if let Some(v) = get(stringify!($field))? {
                    self.$field = $how(stringify!($field), &v)?;
                }
            };
        }
        let text = |_: &str, v: &str| -> Result<String, String> { Ok(v.to_string()) };
        let some_text = |_: &str, v: &str| -> Result<Option<String>, String> { Ok(Some(v.to_string()).filter(|v| !v.is_empty())) };
        let path = |_: &str, v: &str| -> Result<PathBuf, String> { Ok(PathBuf::from(v)) };
        let some_path = |_: &str, v: &str| -> Result<Option<PathBuf>, String> { Ok(Some(PathBuf::from(v)).filter(|p| !p.as_os_str().is_empty())) };
        let list = |_: &str, v: &str| -> Result<Vec<String>, String> { Ok(v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()) };
        let store = |f: &str, v: &str| -> Result<StoreKind, String> {
            match v.trim().to_ascii_lowercase().as_str() {
                "memory" => Ok(StoreKind::Memory),
                "file" => Ok(StoreKind::File),
                "sqlite" => Ok(StoreKind::Sqlite),
                _ => Err(format!("BEAM_{}: expected memory, file or sqlite, got '{v}'", f.to_ascii_uppercase())),
            }
        };
        let log_format = |f: &str, v: &str| -> Result<LogFormat, String> {
            match v.trim().to_ascii_lowercase().as_str() {
                "text" => Ok(LogFormat::Text),
                "json" => Ok(LogFormat::Json),
                _ => Err(format!("BEAM_{}: expected text or json, got '{v}'", f.to_ascii_uppercase())),
            }
        };
        set!(listen, text);
        set!(metrics_listen, some_text);
        set!(data_dir, path);
        set!(web_dir, some_path);
        set!(store, store);
        set!(allowed_origins, list);
        set!(behind_proxy, flag);
        set!(log, text);
        set!(log_format, log_format);
        set!(admin_user, some_text);
        set!(admin_password, some_text);
        set!(cookie_secure, flag);
        set!(session_idle_minutes, parse);
        set!(session_absolute_hours, parse);
        set!(snapshot_every, parse);
        set!(idle_unload_seconds, parse);
        set!(max_message_bytes, parse);
        set!(max_upload_bytes, parse);
        set!(max_model_bytes, parse);
        set!(max_connections_per_user, parse);
        set!(submits_per_second, parse);
        set!(presence_per_second, parse);
        set!(login_failures_per_minute, parse);
        set!(login_failures_per_ip_per_minute, parse);
        set!(api_requests_per_minute, parse);
        set!(mcp, flag);
        set!(mcp_max_objects, parse);
        set!(argon2_memory_kib, parse);
        set!(argon2_iterations, parse);
        set!(argon2_parallelism, parse);
        set!(audit_keep_days, parse);
        set!(backup_dir, some_path);
        set!(backup_time, text);
        set!(backup_keep_daily, parse);
        set!(backup_keep_monthly, parse);
        Ok(())
    }

    fn check(&self) -> Result<(), String> {
        if !OWASP_ARGON2.iter().any(|&(m, t)| self.argon2_memory_kib >= m && self.argon2_iterations >= t) || self.argon2_parallelism == 0 {
            return Err(format!(
                "argon2 cost {} KiB × {} iterations is below OWASP's minimum (19456 KiB × 2, or an equivalent pair)",
                self.argon2_memory_kib, self.argon2_iterations
            ));
        }
        if self.snapshot_every == 0 || self.submits_per_second == 0 || self.presence_per_second == 0 {
            return Err("snapshot_every, submits_per_second and presence_per_second must be at least 1".into());
        }
        if self.max_model_bytes == 0 || self.max_connections_per_user == 0 {
            return Err("max_model_bytes and max_connections_per_user must be at least 1".into());
        }
        if self.metrics_listen.as_ref() == Some(&self.listen) {
            return Err("metrics_listen must be another address than listen".into());
        }
        if self.session_idle_minutes == 0 || self.session_absolute_hours == 0 {
            return Err("session timeouts must be at least 1".into());
        }
        // Below 30, the database would refuse (`store/sqlite.rs`).
        if !(30..=3650).contains(&self.audit_keep_days) {
            return Err("audit_keep_days must be 30 to 3650".into());
        }
        if self.backup_keep_daily == 0 {
            return Err("backup_keep_daily must be at least 1".into());
        }
        if self.backup_minute().is_none() {
            return Err(format!("backup_time: expected HH:MM (UTC), got '{}'", self.backup_time));
        }
        if self.backup_dir.is_some() && self.store != StoreKind::Sqlite {
            return Err("backup_dir needs store = \"sqlite\"; with the file store, stop the server and copy data_dir".into());
        }
        Ok(())
    }

    /// `backup_time` in minutes after midnight.
    pub fn backup_minute(&self) -> Option<u32> {
        let (h, m) = self.backup_time.trim().split_once(':')?;
        let part = |s: &str, below: u32| s.parse::<u32>().ok().filter(|v| s.len() == 2 && *v < below);
        Some(part(h, 24)? * 60 + part(m, 60)?)
    }

    /// The session cookie's name: `__Host-` needs `Secure`.
    pub fn cookie_name(&self) -> &'static str {
        if self.cookie_secure {
            "__Host-beam"
        } else {
            "beam"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn defaults_are_safe() {
        let c = Config::load(None, &env(&[])).unwrap();
        assert!(c.cookie_secure);
        assert_eq!(c.cookie_name(), "__Host-beam");
        assert_eq!((c.argon2_memory_kib, c.argon2_iterations, c.argon2_parallelism), (19456, 2, 1));
        assert_eq!((c.session_idle_minutes, c.session_absolute_hours), (30, 12));
        assert_eq!(c.max_message_bytes, 8 << 20);
        assert_eq!((c.listen.as_str(), c.metrics_listen), ("127.0.0.1:8080", None));
        assert!(Config::load(None, &env(&[("BEAM_METRICS_LISTEN", "127.0.0.1:8080")])).unwrap_err().contains("another address"));
    }

    #[test]
    fn the_environment_overrides_the_file_and_files_hold_secrets() {
        let dir = std::env::temp_dir().join(format!("beam-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("beam.toml");
        std::fs::write(&file, "listen = \"0.0.0.0:9000\"\nstore = \"memory\"\nsnapshot_every = 5\nallowed_origins = [\"https://a.example\"]\n").unwrap();
        let secret = dir.join("pw.txt");
        std::fs::write(&secret, "s3cret password\n").unwrap();
        let secret = secret.to_string_lossy().to_string();
        let c = Config::load(
            Some(&file),
            &env(&[
                ("BEAM_SNAPSHOT_EVERY", "7"),
                ("BEAM_ADMIN_USER", "root"),
                ("BEAM_ADMIN_PASSWORD", "ignored"),
                ("BEAM_ADMIN_PASSWORD_FILE", &secret),
                ("BEAM_COOKIE_SECURE", "false"),
                ("BEAM_ALLOWED_ORIGINS", "https://b.example, https://c.example"),
            ]),
        )
        .unwrap();
        assert_eq!(c.listen, "0.0.0.0:9000");
        assert_eq!(c.store, StoreKind::Memory);
        assert_eq!(c.snapshot_every, 7);
        assert_eq!(c.admin_user.as_deref(), Some("root"));
        assert_eq!(c.admin_password.as_deref(), Some("s3cret password"));
        assert_eq!(c.cookie_name(), "beam");
        assert_eq!(c.allowed_origins, ["https://b.example", "https://c.example"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn backup_settings() {
        let with = |vars: &[(&str, &str)]| Config::load(None, &env(vars));
        let c = with(&[("BEAM_STORE", "sqlite"), ("BEAM_BACKUP_DIR", "/backups"), ("BEAM_BACKUP_TIME", "23:45")]).unwrap();
        assert_eq!((c.backup_minute(), c.backup_keep_daily, c.backup_keep_monthly), (Some(23 * 60 + 45), 30, 12));
        assert!(with(&[("BEAM_STORE", "file"), ("BEAM_BACKUP_DIR", "/backups")]).unwrap_err().contains("file store"));
        for bad in ["24:00", "2:00", "02:60", "02", ""] {
            assert!(with(&[("BEAM_BACKUP_TIME", bad)]).unwrap_err().contains("backup_time"), "{bad}");
        }
        assert!(with(&[("BEAM_BACKUP_KEEP_DAILY", "0")]).is_err());
        assert_eq!((c.audit_keep_days, with(&[("BEAM_AUDIT_KEEP_DAYS", "29")]).is_err()), (365, true));
    }

    #[test]
    fn weak_password_hashing_and_unknown_keys_are_refused() {
        let err = Config::load(None, &env(&[("BEAM_ARGON2_MEMORY_KIB", "4096")])).unwrap_err();
        assert!(err.contains("OWASP"), "{err}");
        // An equivalent OWASP pair is fine.
        Config::load(None, &env(&[("BEAM_ARGON2_MEMORY_KIB", "12288"), ("BEAM_ARGON2_ITERATIONS", "3")])).unwrap();
        assert!(toml::from_str::<Config>("lisen = \"x\"").is_err());
        assert!(Config::load(None, &env(&[("BEAM_COOKIE_SECURE", "maybe")])).is_err());
    }
}
