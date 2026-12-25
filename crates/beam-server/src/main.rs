//! `beam-server [--config <file>]`: run the server (configuration: `docs/operations/server.md`).
//! `beam-server healthcheck [<url>]`: exit 0 when `/healthz` answers 200 (the container's
//! health check; the runtime image has no shell or curl).
//! `beam-server backup | backups | verify-backup | restore`: story 72, see `backup.rs`; subcommands
//! because that image has no other program either.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use beam_server::{Config, LogFormat};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("healthcheck") {
        return healthcheck(args.get(1).cloned());
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "beam-server [--config <file>]
beam-server healthcheck [<url>]
beam-server backup                          make a backup now (the server can be running)
beam-server backups                         list the backups
beam-server verify-backup [<backup>]        check a backup, without a name the latest one
beam-server restore <backup> [--replace] [--with-deleted-users]
                                            put a backup back (stop the server first)
Settings, also for backups: docs/operations/server.md (file, then BEAM_* environment variables)"
        );
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("beam-server {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let file = args
        .iter()
        .position(|a| a == "--config")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("BEAM_CONFIG").map(PathBuf::from));
    let config = match Config::load(file.as_deref(), &|k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("beam-server: {e}");
            return ExitCode::from(2);
        }
    };
    let command: Vec<&str> = positional(&args);
    if !command.is_empty() {
        return match backup_command(&config, &command, &|option| args.iter().any(|a| a == option)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("beam-server: {e}");
                ExitCode::FAILURE
            }
        };
    }
    init_logs(&config);
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    match runtime.block_on(run(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "the server stopped");
            ExitCode::FAILURE
        }
    }
}

/// The arguments that are neither options nor `--config`'s value.
fn positional(args: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => drop(args.next()),
            a if a.starts_with("--") => {}
            a => out.push(a),
        }
    }
    out
}

#[cfg(not(feature = "sqlite-system"))]
fn backup_command(_: &Config, _: &[&str], _: &dyn Fn(&str) -> bool) -> Result<(), String> {
    Err("this server was built without SQLite (cargo feature `sqlite`) and has no backup commands; stop it and copy data_dir".into())
}

#[cfg(feature = "sqlite-system")]
fn backup_command(config: &Config, command: &[&str], has: &dyn Fn(&str) -> bool) -> Result<(), String> {
    use beam_server::{backup, StoreKind};
    if config.store != StoreKind::Sqlite {
        return Err("backups need store = \"sqlite\"; with the file store, stop the server and copy data_dir".into());
    }
    let dir = || config.backup_dir.clone().ok_or("no folder for backups: set backup_dir (BEAM_BACKUP_DIR)");
    // A name from the list, or a folder anywhere.
    let find = |name: &str| match &config.backup_dir {
        Some(dir) if dir.join(name).is_dir() => dir.join(name),
        _ => PathBuf::from(name),
    };
    let describe = |m: &backup::Manifest| format!("{} models, {} users, {} MB", m.models.len(), m.users, m.size().div_ceil(1 << 20));
    let unreadable = |models: &[String]| match models {
        [] => Ok(()),
        _ => Err(format!("could not be read when the backup was made (the database in it has what there is): {}", models.join("; "))),
    };
    match command {
        ["backup"] => {
            let made = backup::create_by_command(&config.data_dir, &dir()?, config.backup_keep_daily, config.backup_keep_monthly)?;
            println!("{}: {}, checked", made.path.display(), describe(&made.manifest));
            for name in &made.deleted {
                println!("deleted {name}");
            }
            if let Some(e) = made.not_deleted {
                return Err(format!("the backup is good, but deleting old ones failed: {e}"));
            }
            unreadable(&made.unreadable)
        }
        ["backups"] => {
            for b in backup::list(&dir()?)? {
                match b.manifest {
                    Ok(m) => println!("{}  {}  (server {})", b.name, describe(&m), m.server),
                    Err(e) => println!("{}  NOT USABLE: {e}", b.name),
                }
            }
            Ok(())
        }
        ["verify-backup"] | ["verify-backup", _] => {
            let path = match command.get(1) {
                Some(name) => find(name),
                None => {
                    let dir = dir()?;
                    let latest = backup::list(&dir)?.pop().ok_or("there is no backup")?;
                    dir.join(latest.name)
                }
            };
            let report = backup::verify(&path)?;
            for m in &report.manifest.models {
                println!("{}  version {}  {:?}", m.id, m.version, m.name);
            }
            if !report.problems.is_empty() {
                return Err(format!("{} is not usable: {}", path.display(), report.problems.join("; ")));
            }
            println!("{} is good: {}", path.display(), describe(&report.manifest));
            unreadable(&report.unreadable)
        }
        ["restore", name] => {
            let restored = backup::restore(&find(name), &config.data_dir, has("--replace"), has("--with-deleted-users"))?;
            println!("restored: {}", describe(&restored.manifest));
            if let Some(aside) = restored.moved {
                println!("the database that was there is in {}", aside.display());
            }
            if let Some(e) = restored.not_noted {
                println!("this restore is not in the audit log: {e}");
            }
            for (id, n) in &restored.deleted_again {
                println!("deleted again, because the account was deleted after this backup: Former user #{n} ({id})");
            }
            if let Some(e) = restored.deletions_unknown {
                println!("ACCOUNTS DELETED SINCE THE NEWEST BACKUP CAN BE BACK, delete them again: {e}");
            }
            println!("Passwords, roles, invite links and access tokens are again as they were in the backup, also those revoked since: check them.");
            println!("Open browser tabs show the restored models once the server runs; what was done since the backup is not in them.");
            for m in &restored.unreadable {
                println!("could not be read when the backup was made: {m}");
            }
            Ok(())
        }
        _ => Err(format!("unknown command {:?}; see beam-server --help", command.join(" "))),
    }
}

fn init_logs(config: &Config) {
    // The MCP library notes every request at `info`, and what is in it below that. `log` can still name `rmcp`.
    let filter = |log: &str| tracing_subscriber::EnvFilter::try_new(format!("rmcp=warn,{log}"));
    let filter = filter(&config.log).or_else(|_| filter("info")).expect("a filter of ours");
    let builder = tracing_subscriber::fmt().with_env_filter(filter).with_target(false);
    match config.log_format {
        LogFormat::Json => builder.json().flatten_event(true).init(),
        LogFormat::Text => builder.init(),
    }
}

async fn run(config: Config) -> Result<(), String> {
    // One server per data folder; a restore looks at this lock too.
    #[cfg(feature = "sqlite-system")]
    let _lock = match config.store {
        beam_server::StoreKind::Memory => None,
        _ => {
            std::fs::create_dir_all(&config.data_dir).map_err(|e| format!("{}: {e}", config.data_dir.display()))?;
            Some(beam_server::backup::lock_data(&config.data_dir)?)
        }
    };
    let store = beam_server::open_store(&config)?;
    let listener = tokio::net::TcpListener::bind(&config.listen).await.map_err(|e| format!("{}: {e}", config.listen))?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        listen = %config.listen,
        store = ?config.store,
        data = %config.data_dir.display(),
        web = ?config.web_dir,
        "Beam server starting"
    );
    if !config.cookie_secure {
        tracing::warn!("cookie_secure is off: the session cookie travels without Secure (local development only)");
    }
    let app = beam_server::App::new(config, store)?;
    app.ensure_admin().await?;
    #[cfg(feature = "sqlite-system")]
    beam_server::backup::start_schedule(&app);
    beam_server::audit::start(&app);
    beam_server::metrics::listen(&app).await?;
    beam_server::serve(app, listener, shutdown_signal()).await.map_err(|e| e.to_string())
}

/// Ctrl+C, or SIGTERM (`docker stop`).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = term => {}
    }
}

/// `GET /healthz` over plain HTTP/1.0 without any library.
fn healthcheck(url: Option<String>) -> ExitCode {
    let url = url.unwrap_or_else(|| {
        let listen = std::env::var("BEAM_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
        let port = listen.rsplit(':').next().unwrap_or("8080").to_string();
        format!("http://127.0.0.1:{port}/healthz")
    });
    let Some(rest) = url.strip_prefix("http://") else {
        eprintln!("healthcheck: only http:// URLs");
        return ExitCode::FAILURE;
    };
    let (host, path) = rest.split_once('/').map(|(h, p)| (h.to_string(), format!("/{p}"))).unwrap_or((rest.to_string(), "/".into()));
    let check = || -> std::io::Result<bool> {
        let addr = host.to_socket_addrs()?.next().ok_or_else(|| std::io::Error::other("no address"))?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        write!(stream, "GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n")?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        Ok(response.starts_with("HTTP/1.0 200") || response.starts_with("HTTP/1.1 200"))
    };
    match check() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("healthcheck: {url} did not answer 200");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("healthcheck: {url}: {e}");
            ExitCode::FAILURE
        }
    }
}
