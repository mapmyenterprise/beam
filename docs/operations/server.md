# Running the Beam server

The Beam server lets 2–5 people edit one model at the same time (backlog E8, E11). It is one
program, `beam-server`, that serves the web app, keeps the shared models and syncs every change
over a WebSocket. Beam without a server keeps working as before: the server is optional.

Design: `docs/collaboration-concept.md` (§3 protocol, §5 persistence, §6 accounts). Code:
`crates/beam-server`.

## Install with Docker (recommended)

You need Docker with the compose plugin, and for TLS a host name that points at the machine.

1. Get the repository (or just `Dockerfile`, `docker-compose.yml`, `deploy/` and the source).
2. Put the first administrator's password into a file. The container runs as its own user and must be
   able to read the file, so the folder is closed to others, not the file:

   ```sh
   mkdir -p -m 700 secrets
   printf '%s' 'a long password' > secrets/beam_admin_password
   chmod 644 secrets/beam_admin_password
   ```

3. Try it on this machine (plain HTTP, port published on `127.0.0.1` only):

   ```sh
   docker compose up -d --build
   ```

   Open http://localhost:8080 and sign in as `admin` with that password. Browsers accept the
   secure session cookie on `localhost` without TLS.

4. For a team: TLS through Caddy, which gets the certificate itself. Remove the `ports:` lines of
   the `beam` service in `docker-compose.yml` (the app port is then never published), then:

   ```sh
   BEAM_HOST=beam.example.com BEAM_ORIGIN=https://beam.example.com BEAM_BEHIND_PROXY=true \
     docker compose --profile tls up -d --build
   ```

The container runs as a non-root user (UID 65532) on a distroless image without a shell, with a
read-only root filesystem and all capabilities dropped. Everything it writes is in the `beam-data`
volume (`/data`: `beam.db` and its WAL files, copies made before a migration) and the `beam-backups`
volume (`/backups`, see "Backup and restore"). The admin password
is used only while the server has no administrator; changing the file later changes nothing.

### Upgrade

1. Make a backup: `docker compose exec beam /app/beam-server backup`. A server up to 0.4.0 does not know this
   command yet; for that one upgrade, copy the volume while it is stopped:
   `docker compose stop beam && docker run --rm -v beam_beam-data:/data -v "$PWD":/backup debian:stable-slim tar czf /backup/beam-data.tgz -C /data .`
2. `git pull`, then `docker compose up -d --build`.
3. A new version that changes the database schema copies the database to
   `beam.db.v<old>-<time>.bak` in the volume before it migrates (forward only).

**Rollback:** stop the server, `restore` the backup of step 1 with `--replace` (or unpack the copy, or use
the `.bak` the migration made, as `beam.db`), start the previous image. A server never opens a database
newer than itself; it stops with a message instead. When the previous image is 0.4.0 or older, everyone
closes the browser tabs with a model and opens it again: those servers cannot tell a tab that was ahead of
the restored model.

## Run without Docker

```sh
cd web && npm ci && npm run build && cd ..
cargo run --release -p beam-server --features sqlite
```

with, for example, `BEAM_WEB_DIR=web/dist BEAM_ADMIN_USER=admin BEAM_ADMIN_PASSWORD_FILE=secret.txt`.
Without the `sqlite` feature (no C compiler at hand) use `BEAM_STORE=file`: plain files in the data
folder, the same behaviour.

**Windows with the GNU toolchain** (this project's development machines): the server's
dependencies (tokio, getrandom) link Windows functions with `raw-dylib`, which needs binutils'
`dlltool` and `as`, and the bundled SQLite needs a C compiler. Both come with WinLibs GCC (MSVCRT
runtime, `winget install BrechtSanders.WinLibs.POSIX.MSVCRT`); put its `mingw64/bin` on `PATH`
before `cargo` (`knowledge/error-log.md`, 2026-12-22).

## Backup and restore

A server with the SQLite store (the Docker image) backs itself up **every night** into the folder
`backup_dir`; `docker-compose.yml` sets it to `/backups`, the volume `beam-backups`. Editing goes on
meanwhile. If the server was off at that time, it makes the backup when it starts.

> **A backup holds everything:** every model, all accounts with their password hashes, the hashes of
> invite links and access tokens, and the audit log: who signed in when, shared, downloaded and administered, for a year.
> Whoever can read it can read every model and try to guess passwords. Beam makes the
> folders and files readable for its own user only (`0700`, `0600`); that is lost on most copies, and
> the files are **not encrypted**. Keep copies encrypted, and as few people as possible near them.
> Accounts you delete stay in the older backups until those are deleted, by default for up to a year; a restore
> deletes them again. More about personal data: [`privacy.md`](privacy.md).
>
> **`beam-backups` is on the same machine as the server.** It helps against mistakes and a damaged
> database, not against a broken disk, a break-in or `docker compose down -v`, which deletes both
> volumes. Copy it to another place: "Copies elsewhere" below.

### What is in a backup

```text
beam-20261224T020000Z/              the time it was made, UTC
  manifest.json                     every file with its size and hash (BLAKE2b, as `b2sum` prints)
  beam.db                           the whole database at that moment
  models/<id> <name>.archimate      every model at that moment: Archi opens it, without Beam
  models/<id> <name>.history.jsonl  its history, one change per line (authors as ids)
```

Measured with three models of 50,000 elements and as many relationships each: the backup took 29 s (82 MB), and
storing a change took 2.4 ms meanwhile instead of 2.3 ms (median; the longest 30 ms instead of 15 ms).

A backup is written under another name first and read back completely: hashes, SQLite's integrity
check, every model loaded from the database and compared with its file. Only then does it get its name,
and only then are old ones deleted: a folder called `beam-…` is a complete, checked backup.

Kept are the last backup of each of the latest 30 days and 12 months that have one, and every backup of
the last two days (`backup_keep_daily`, `backup_keep_monthly`). When something goes wrong, **the log has
an `ERROR`** and nothing is deleted; the next try is an hour later. Administrators see a warning in the app, also when the last good
backup is older than two days, and Prometheus can send an alert ("Watching the server"); Beam itself sends no
messages. In particular:

- **Too little disk space:** a backup starts only when the database fits twice more and 100 MB stay free.
- **A model cannot be read:** the backup is made, with that model only inside `beam.db`, and old backups
  stay until all models can be read again, because one of them can be the last good one.

### Commands

They run next to the server (`docker compose exec`) and use its settings. Exit code 0 means good.

| Command | |
|---|---|
| `docker compose exec beam /app/beam-server backup` | a backup now, for example before an upgrade |
| `docker compose exec beam /app/beam-server backups` | the backups there are |
| `docker compose exec beam /app/beam-server verify-backup [<backup>]` | the check from above again, for the latest or a named one |
| `docker compose run --rm beam restore <backup> [--replace] [--with-deleted-users]` | put one back, with the server stopped |

A backup can also be given as a path, for example a copy that was brought back.

### Restore

1. Stop the server: `docker compose stop beam` (and `litestream`, if you use it).
2. If the volume `beam-backups` is lost too, bring a copy back:

   ```sh
   docker compose create beam
   docker run --rm -v beam_beam-backups:/backups -v "$PWD/copy":/copy:ro debian:stable-slim \
     sh -c 'cp -r /copy/beam-20261224T020000Z /backups/ && chown -R 65532:65532 /backups'
   ```

3. `docker compose run --rm beam backups` shows what there is, then
   `docker compose run --rm beam restore beam-20261224T020000Z`. The backup is checked first.
   - It refuses while anything has the database open.
   - It refuses when there is a database already, and says which models in it are newer. With `--replace`
     that database is moved to `/data/before-restore-<time>/`, never deleted. Remove the folder when you
     are sure.
4. `docker compose up -d`. Sign in, open a model.
5. The audit log is the one of the backup, too, with an entry for the restore. What was logged since is in the database
   that was moved aside; keep it if you may need it.
6. **Accounts are as they were then:** passwords changed since are the old ones; roles, invite links and access tokens taken
   away since work again. Only **deleted accounts stay deleted**: `restore` deletes them again and lists them, or warns when
   it cannot know all of them ([`privacy.md`](privacy.md#after-a-restore)). `--with-deleted-users` brings them back. Go through the accounts; a new password for a user ends all
   their tokens.
7. Browser tabs in which a model was open need nothing: they connect again by themselves and show the restored
   model. Changes that were still waiting in a tab are made on it; for one that no longer fits, the tab says so.
   This does not depend on how the database was put back (this command, Litestream, a copy of the folder), only on
   the server being stopped meanwhile.

**Practise it.** Once a month, on another machine or under another project name, so that nothing of the
running server is touched:

```sh
docker compose -p beam-drill create beam
docker run --rm -v beam-drill_beam-backups:/backups -v "$PWD/copy":/copy:ro debian:stable-slim \
  sh -c 'cp -r /copy/beam-* /backups/ && chown -R 65532:65532 /backups'
docker compose -p beam-drill run --rm beam verify-backup
docker compose -p beam-drill run --rm beam restore <backup>
docker compose -p beam-drill down -v        # only the drill's volumes
```

Now and then open a file from `models/` in Archi, too.

### Copies elsewhere

Beam does not do this part. At least one copy belongs on another machine, encrypted, and where the
server's machine cannot change or delete it (an attacker on the server would otherwise take the backups
along). For example with [restic](https://restic.net), which encrypts before it sends, once a night after
Beam's backup, from the host:

- `docker compose cp beam:/backups/. ./copy` or a mount of the volume gives you the files.
- `restic backup ./copy` to a server or an object store. Keep restic's password somewhere other than on
  this machine: without it the copy is worthless.
- Immutable: a bucket with *object lock* in compliance mode, for at least 30 days, or a target whose key
  for this machine may only add (restic's REST server with `--append-only`).
- Delete `./copy` afterwards, or keep it readable for root only.

Then check that it works: bring a copy back from there and run the drill above.

### Continuous replication (optional)

A nightly backup can lose a day. [Litestream](https://litestream.io) sends every change of the database to
another place within seconds, and can restore any moment of the last 7 days
(`deploy/litestream.yml`). It comes in addition to the nightly backups: it copies the database as it is,
and checks no model.

1. Write `secrets/litestream.env` (`chmod 600`) with the target and its keys; the
   [guides](https://litestream.io/guides/) have the addresses for S3, Azure, SFTP and others. Litestream 0.5
   **cannot encrypt**: choose a target that does.

   ```sh
   LITESTREAM_URL=s3://my-bucket/beam-1
   LITESTREAM_ACCESS_KEY_ID=…
   LITESTREAM_SECRET_ACCESS_KEY=…
   ```

2. `docker compose -f docker-compose.yml -f deploy/litestream.compose.yml up -d`, and use the two `-f` in every
   later command (or set `COMPOSE_FILE=docker-compose.yml:deploy/litestream.compose.yml`).
3. `docker compose logs litestream` must be free of errors. Beam does not know how far behind it is; Litestream has
   metrics of its own ("Watching the server").

**Restoring from it,** when the volume `beam-data` is lost (both services stopped):

```sh
docker compose run --rm --no-deps litestream restore -integrity-check full /data/beam.db
```

`-timestamp 2026-12-24T10:15:00Z` gives an earlier moment. It writes only where no database is; an old one
has to be moved away first with its files `beam.db-wal`, `beam.db-shm` and `.beam.db-litestream`. Then:

- Give `LITESTREAM_URL` **a new path** (`…/beam-2`) before Litestream starts again, also after a `restore` of
  Beam's own: the old copy stays whole, and two histories never meet in one place.
- Start, and run `beam-server backup`: it loads every model and so checks what came back.
- Steps 5 to 7 of "Restore" hold here, too; Litestream writes no entry into the audit log.

### Without SQLite

`backup_dir` and the commands need `store = "sqlite"`; with the file store the server says so and stops.
There, stop the server and copy the whole `data_dir`. To restore, put it back.

## Watching the server

Three things tell that something is wrong: the server's log (`ERROR`), the warning administrators see in the app
(**Server Status…** in the account menu has the reason and what to do), and metrics for
[Prometheus](https://prometheus.io), which can wake somebody up. `/healthz` and `/readyz` are for the container and a
load balancer: `/readyz` only says whether the store can write, never anything about backups.

### Metrics

Off by default. `metrics_listen` gives them **an address of their own**, `http://<address>/metrics`, without a sign-in:
whoever reaches it can read how much this server is used, but no names, ids or models. It never belongs on the
internet. With Docker, set `BEAM_METRICS_LISTEN=0.0.0.0:9464` for `docker compose up`, do **not** add it to `ports:`,
and run Prometheus in the same network:

```yaml
scrape_configs:
  - job_name: beam
    static_configs:
      - targets: ["beam:9464"]
```

| Metric | |
|---|---|
| `beam_info{version}` | 1; the server's version |
| `beam_transactions_total` | changes stored |
| `beam_refusals_total{code}` | changes refused: `forbidden`, `not-found`, `changed`, … |
| `beam_store_seconds` | histogram: time to store a change, before anyone sees it |
| `beam_store_failures_total` | changes that could not be stored |
| `beam_audit_failures_total` | entries the audit log could not take |
| `beam_connections`, `beam_event_streams`, `beam_models_loaded` | open tabs with a model, event streams of programs, models in memory |
| `beam_http_requests_total{route,method,status}` | requests; the route as in the tables of this guide and `docs/api.md`, `other` for the web app |
| `beam_sign_ins_total{result}` | `ok`, `failed`, `limited` (refused after too many failures) |
| `beam_backup_configured` | 1 if there is a `backup_dir`; only then the next three |
| `beam_backup_last_success_timestamp_seconds` | when the last good backup was made, by schedule or command; 0: none yet |
| `beam_backup_last_attempt_success` | 0 after a failed one, until there is a new backup |
| `beam_backup_unreadable_models` | models missing in the last backup |
| `beam_database_bytes`, `beam_data_free_bytes` | size of the database with its write-ahead log (SQLite), free space at `data_dir` (only in a server built with SQLite) |

Counters begin at 0 when the server starts. Rules to begin with:

```yaml
groups:
  - name: beam
    rules:
      - alert: BeamDown
        expr: up{job="beam"} == 0
        for: 5m
      - alert: BeamCannotStore            # changes are refused, people lose time
        expr: increase(beam_store_failures_total[10m]) > 0
      - alert: BeamBackupOld              # or none at all yet
        expr: time() - beam_backup_last_success_timestamp_seconds > 2 * 86400
        for: 1h
      - alert: BeamBackupFailed           # tried again every hour
        expr: beam_backup_last_attempt_success == 0
        for: 2h
      - alert: BeamBackupIncomplete
        expr: beam_backup_unreadable_models > 0
      - alert: BeamDiskFull               # a backup needs twice the database and 100 MB
        expr: beam_data_free_bytes < 2 * beam_database_bytes + 5e8
        for: 15m
      - alert: BeamAuditLogGap
        expr: increase(beam_audit_failures_total[1h]) > 0
      - alert: BeamSlowStore              # one in twenty changes takes longer than a quarter of a second
        expr: histogram_quantile(0.95, rate(beam_store_seconds_bucket[15m])) > 0.25
        for: 15m
      - alert: BeamPasswordGuessing
        expr: increase(beam_sign_ins_total{result=~"failed|limited"}[10m]) > 50
```

**Litestream** knows better than Beam how the replication is doing. `addr: ":9090"` at the top of `deploy/litestream.yml` turns on
[its metrics](https://litestream.io/reference/metrics/). There is none for the lag in seconds; its guide recommends to
watch that it goes on, and its errors:

```yaml
      - alert: LitestreamStopped
        expr: increase(litestream_sync_count[10m]) == 0
        for: 5m
      - alert: LitestreamErrors
        expr: increase(litestream_sync_error_count[5m]) > 0 or increase(litestream_replica_operation_errors_total[5m]) > 0
```

### Audit log

**Audit Log…** in the account menu, for administrators: who signed in or failed to, signed out, changed or set a password;
created, renamed, disabled, enabled or deleted a user, or exported what is stored about one; gave or took administrator rights, roles and invite links; made and
revoked access tokens; put a model on the server, downloaded or exported it; and every backup, failed backup and
restore. It can be filtered and exported as CSV; an export is an entry, too. There is no entry for deleting a model, because
the server cannot do that yet.

- **It is separate from the history** of the models, which says who changed what in them. **Opening** a model in the browser
  or reading it over the API is not in the audit log, only taking the file (story 190). What somebody saves
  from a model that is open in their browser, no server can see.
- **Kept for 365 days** (`audit_keep_days`), then deleted. The server only ever adds to it, and SQLite refuses to change an
  entry or to delete one younger than 30 days. That is protection against mistakes, not against somebody who has the database file:
  against that, export it now and then to another place, or keep the backups where the server cannot change them.
- **It has ids, no names**, as the history does; the app shows the names of today, and a deleted user as "Former user #n". An
  export has the names of the moment it is made: delete such files yourself. No addresses, no passwords, no tokens, no names of
  tokens, nothing that was typed as a user name (sometimes that is the password).
- **Addresses** are only in the server's own log (`signed in`, `sign-in failed`), at the same time as the entry. Keep that
  log for 30 days at most (requirement PRIV-2): `docker-compose.yml` limits its size only; how to set an age is in
  [`privacy.md`](privacy.md#the-logs).
- **Failed sign-ins:** at most 20 a minute get an entry, the others are counted in one, so that nobody fills the disk from
  outside.
- **When an entry cannot be written** (a full disk): changes of accounts, roles, links and tokens are refused, because entry and change
  are one write. Signing in and out, downloads and backups go on, so that people get at their models and
  you at the server; the entry is in the server's log as `NOT IN THE AUDIT LOG`, administrators see a warning, and
  `beam_audit_failures_total` goes up.

Measured on a development machine with other work going on: a role change took 3.7 ms with its entry instead of 3.0 ms
(median). Storing a change of a model took 4.2 ms while metrics were scraped without a pause, 4.3 ms while somebody searched
500,000 entries, and 4.0 ms otherwise.

## Configuration

A TOML file (`beam-server --config beam.toml` or `BEAM_CONFIG=beam.toml`), then environment
variables over it: `BEAM_` and the key in upper case. Every variable can be given as
`BEAM_<KEY>_FILE` naming a file that holds the value (Docker secrets); the file wins.

| Key | Default | Meaning |
|---|---|---|
| `listen` | `127.0.0.1:8080` (image: `0.0.0.0:8080`) | address and port |
| `metrics_listen` | none | address and port for `/metrics` ("Watching the server"); not for the internet |
| `data_dir` | `data` (image: `/data`) | where the store keeps its files |
| `store` | `sqlite` if built with it, else `file` | `sqlite`, `file` or `memory` (nothing kept) |
| `web_dir` | none (image: `/app/web`) | the built web app (`web/dist`); none: API only |
| `admin_user`, `admin_password` | none | the first administrator, set up at start while the server has no active administrator; give the password as `BEAM_ADMIN_PASSWORD_FILE` |
| `allowed_origins` | empty | origins allowed to open the WebSocket, send changing requests and use `/mcp` (comma-separated in the environment); empty: the `Origin` must be the host the request went to |
| `behind_proxy` | `false` | the client address is the last `X-Forwarded-For` entry (set it behind Caddy) |
| `cookie_secure` | `true` | `false` only for development over plain HTTP from another host: cookie `beam` without `Secure` instead of `__Host-beam` |
| `session_idle_minutes`, `session_absolute_hours` | 30, 12 | session timeouts |
| `snapshot_every` | 200 | a model snapshot every this many transactions (and when its last user leaves) |
| `idle_unload_seconds` | 600 | a model nobody has open is unloaded after this time |
| `max_message_bytes` | 8388608 | largest WebSocket message from a client; it limits an import into a shared model (about 260 bytes per element or relationship without documentation). The client is told and refuses a larger import before it changes anything |
| `max_upload_bytes` | 67108864 | largest `.archimate` upload |
| `max_model_bytes` | 268435456 | largest model unpacked (its XML and images). A larger upload is refused; a shared model that has grown to it takes only deletions and undo until it is smaller. Models that are larger already still open |
| `max_connections_per_user` | 50 | windows with a shared model and [event streams](../api.md#events) one user may have open at the same time, together |
| `submits_per_second` | 50 | commands per connection and second; more closes the connection. A message counts as one command per MB begun. Also the commands per second one user may send to `/api/v1` and `/mcp`, over all their access tokens; more get `429` |
| `presence_per_second` | 10 | presence updates relayed per connection and second; the rest are merged |
| `login_failures_per_minute`, `login_failures_per_ip_per_minute` | 5, 20 | failed sign-ins before `429`; the second also for wrong access tokens |
| `api_requests_per_minute` | 600 | requests to `/api/v1` and `/mcp` per minute and user, over all their access tokens, reads and changes |
| `mcp` | `true` | `/mcp`, where language models work on the shared models ("Language models"); `false`: not there |
| `mcp_max_objects` | 500 | objects one change over `/mcp` may add, change or remove |
| `argon2_memory_kib`, `argon2_iterations`, `argon2_parallelism` | 19456, 2, 1 | password hashing cost; below OWASP's minimum is refused |
| `audit_keep_days` | 365 | how long the audit log keeps an entry, 30 to 3650 |
| `backup_dir` | none (`docker-compose.yml`: `/backups`) | the folder for backups; set: one every day ("Backup and restore"); needs `store = "sqlite"` |
| `backup_time` | `02:00` | when, `HH:MM` in UTC |
| `backup_keep_daily`, `backup_keep_monthly` | 30, 12 | how many days and months keep their last backup |
| `log`, `log_format` | `info`, `text` (image: `json`) | log filter (`beam_server=debug,info`) and format |

Only one server can use a data folder: a second one stops with a message (`beam.lock`).

`beam-server healthcheck [url]` exits 0 when `/healthz` answers (the image's health check).

## Accounts and roles

- Administrators create accounts (`POST /api/users`), reset passwords, disable or delete accounts and
  grant or revoke administrator rights. User names are lower case, 1–64 of
  `a–z 0–9 . - _ @`; passwords at least 8 characters. Passwords are stored as argon2id hashes.
- Whoever uploads a model owns it. Owners give others the role `owner`, `editor` or `viewer`;
  a model keeps at least one owner. Viewers follow every change but cannot change anything.
  **Administrators act as owners of every model** (decision 2026-12-22).
- **Disabling** an account signs the user out at once; roles and name stay, and it can be enabled
  again. **Deleting** removes the name, the password, every role, access token and invite link; the history keeps the
  pseudonymous id, shown as "Former user #n" ([`privacy.md`](privacy.md) has the details and what is left to do). A model whose only owner is deleted stays with the
  administrators. The user name can then be used for somebody else, who gets a new id.
- The server keeps at least one administrator who can sign in (`409 last-admin`).
- A user changes their own password with the current one; their other sessions end, and so do their
  access tokens. The same happens when an administrator resets it.
- **Access tokens** (menu ▸ Access Tokens…) let other programs read the user's models, and change them if the
  user chose that for the token, through the [REST API](../api.md). Changes are in the history with the user's
  name; the log has `model changed over the API` with user, model and version. A token never allows more than its user may do at that moment; it has an expiry
  (90 days unless they choose otherwise, 365 at most). It is refused while the account is disabled and
  deleted with it. The server stores only a hash and never logs a token.
- **Invite links:** an owner makes a link for the role `editor` or `viewer`, valid 7 days unless
  they choose otherwise (1–365), for one user (default) or for anyone until it expires. Whoever opens
  it signed in gets the role; a link never lowers a role. The server stores only a hash of the token.
  The links of an owner who loses that role, or whose account is disabled or deleted, stop working.
- When a session is ended (sign-out, new password, account disabled or deleted), the WebSockets
  opened with it close with `refused: signed-out`.
- **No administrator can sign in any more** (a forgotten password with nobody to reset it): stop the
  server, take the administrator flag from every account in the store
  (`sqlite3 beam.db "UPDATE users SET admin = 0"`, or `"admin": false` in `store.json`), set
  `admin_user` and a new `admin_password`, start. The account becomes administrator again with that
  password, or is created. Then give the others their rights back.
- Sessions live in the server's memory: **a restart signs everyone out** (decision 2026-12-22).

## HTTP API

What the web app uses, with the session cookie; it can change with every version. **For other programs there
is `/api/v1`, stable and with access tokens: [`docs/api.md`](../api.md).** An access token does not work here.

JSON in camelCase. Errors: `{ "error": "<code>", "message": "…" }` with a fitting status
(`unauthenticated` 401, `invalid-credentials` 401, `forbidden` 403, `origin` 403, `not-found` 404,
`wrong-password` 403, `invalid-invite` 404, `exists` 409, `last-owner` 409, `last-admin` 409, `too-many-tokens` 409,
`invite-expired` 410, `invite-used` 410, `too-many-attempts` 429, `invalid-model` 422, `too-large` 413, `bad-request` 400,
`unavailable` 503, `storage` 500). Requests that change something are refused (`403 origin`) when
they carry an `Origin` header that is not allowed; requests without one (tools) are accepted.

| Request | Who | Answer |
|---|---|---|
| `GET /healthz` | anyone | `200 ok` while the process runs |
| `GET /readyz` | anyone | `200 ready` when the store can write, else `503` |
| `POST /api/login {username, password}` | anyone | `200` the user `{id, username, name, admin}` and `Set-Cookie: __Host-beam=…; Path=/; HttpOnly; SameSite=Lax; Max-Age=43200; Secure` (a new token each time; the old session of that browser ends) |
| `POST /api/logout` | signed in | `204`, the session ends on the server, the cookie is cleared |
| `GET /api/me` | signed in | the user |
| `POST /api/me/password {current, new}` | signed in | `204`; the user's other sessions end and their access tokens stop working, this session stays. `403 wrong-password` (counts like a failed sign-in, then `429`), `400` if the new one is too short, too long or the same |
| `GET /api/me/export` | signed in | what the server has about the user, as a JSON file ([what is in it](privacy.md#somebody-wants-to-know-what-is-stored-about-them)) |
| `GET /api/me/tokens` | signed in | the user's access tokens: `[{id, name, scopes, created, expires, lastUsed}]` (`lastUsed` to the hour, null before the first use) |
| `POST /api/me/tokens {name, days?, scopes?}` | signed in | `201` the same with `token`, which is never shown again. Defaults: 90 days, `["model:read"]`; the other choice is `["model:read", "model:write"]`; `409 too-many-tokens` above 50 |
| `DELETE /api/me/tokens/{id}` | signed in | `204`, the token is revoked |
| `GET /api/users` | admin | all accounts: `[{id, username, name, admin, disabled, created, lastSignIn}]` (`lastSignIn`: null before the first) |
| `POST /api/users {username, password, name?, admin?}` | admin | `201` the account |
| `PATCH /api/users/{id} {name?, admin?, disabled?}` | admin | `200` the account; open connections follow at once; `409 last-admin` |
| `POST /api/users/{id}/password {password}` | admin | `204`; the user's sessions and access tokens end; not for your own account (`400`) |
| `GET /api/users/{id}/export` | admin | the same file about that user |
| `DELETE /api/users/{id}` | admin | `204`; `409 last-admin` |
| `GET /api/status` | admin | `{backup: {configured, lastGood, failure: {time, message}, unreadable, warning}, auditLost}`; `warning`: `failed`, `old` (two days), `unreadable` or null; `auditLost`: when an entry could last not be written, since the start |
| `GET /api/audit?event=&user=&model=&from=&to=&before=&limit=` | admin | `{entries: [{seq, time, event, actor, user, model, detail}], next, keepDays}`, the newest first, 100 by default, 500 at most; `event`: names separated by commas (`crates/beam-server/src/store/audit.rs`), `user`: who did it or whom it was done to, `next`: the `before` of the next page |
| `GET /api/audit/export` | admin | the same as CSV with the same filters; the newest 100,000, with `X-Beam-More: true` if there are older ones |
| `GET /api/models` | signed in | `[{id, name, created, role}]`: the models the caller can open |
| `POST /api/models?name=…` with the `.archimate` file as the body (plain XML or Archi's ZIP) | signed in | `201 {id, name, created, role: "owner"}`; the model starts at version 0 |
| `GET /api/models/{id}` | any role | `{id, name, created, role}` |
| `GET /api/models/{id}/file` | any role | the current model as Archi saves it (ZIP when it shows images); header `X-Beam-Version` |
| `GET /api/models/{id}/grants` | owner | `[{user: {id, username, name, admin}, role}]` |
| `PUT /api/models/{id}/grants/{username} {role}` | owner | `204`; open connections of that user follow at once |
| `DELETE /api/models/{id}/grants/{username}` | owner | `204`; that user's open connections get `refused: no-access` |
| `GET /api/models/{id}/authors` | any role | `[{id, name, former}]`: who the author ids in the history are; `former` is n for a deleted account ("Former user #n"), else null |
| `GET /api/models/{id}/invites` | owner | the links that still work: `[{id, role, created, createdBy, expires, once, uses}]` (`createdBy`: a name) |
| `POST /api/models/{id}/invites {role, days?, once?}` | owner | `201` the invite with `token` and `path` (`m/<id>#invite=<token>`, relative to the web app's root); the token is never shown again. Defaults: 7 days, `once: true` |
| `DELETE /api/models/{id}/invites/{invite}` | owner | `204`, the link is revoked |
| `POST /api/models/{id}/invites/accept {token}` | signed in | `200 {id, name, created, role}` with the caller's role now; `404 invalid-invite` (unknown, revoked, another model), `410 invite-expired`, `410 invite-used` |
| `GET /api/models/{id}/ws` | any role | the WebSocket below |

Times are milliseconds since 1970; ids are `u-…` (users), `m-…` (models) and `i-…` (invites). A model's `name` in
lists follows the model's own name with the next snapshot.

## The WebSocket

`GET /api/models/{id}/ws` upgrades only with a valid session cookie (else `401`) and an allowed
`Origin` (else `403`; browsers always send one, which blocks cross-site WebSocket hijacking). Then
the client speaks `archimate_core::sync` (`web/src/generated/ClientMsg.ts`, `ServerMsg.ts`), one
JSON text frame per message:

1. The client sends `{"type":"join","model":"<id>","protocol":1,"version":null}` within 30 s;
   `model` must be the id of the URL, `version` the last version it has (after a reconnect).
2. The server answers `joined` (`you`: this connection with its role and colour; `peers`: the
   others with their presence; `maxMessage`: the largest message it takes), then `snapshot` (`version` and `file`: base64 of the model with
   all its images) or, when the log still reaches back to `version`, `catchup` (the transactions
   after it). Everyone else gets `peerJoined`.
3. `submit {tx, base, command, ids}` (`ids`: the start of the client's id stream, optional; the
   server then creates the same ids): the server runs the command on the current model, stores the
   transaction, then answers `ack {applied}` to the sender and sends `applied {applied}` to the
   others, or answers `reject {tx, error}` (an `EditError`; `forbidden` for a viewer). A resent
   `tx` gets the same answer again.
4. `presence {presence}` is passed on to the others (`presence {session, presence}`), at most
   ten times a second per connection; it is never stored.
5. When a connection ends, the others get `peerLeft {session}`.

`refused {reason}` ends the connection: `protocol` (another protocol version), `not-found` (no such
model), `no-access` (no role, or the role was taken away), `signed-out` (the session ended; connect
again, a `401` then means: sign in), `bad-request` (first message not a join,
unreadable JSON, a second join, another model than the URL), `rate-limit`, `timeout` (no join in
30 s, or no sign of life for 90 s; the server pings every 30 s), `unavailable` (the model cannot be
loaded), `storage` (the store failed; join again), `too-many-connections` (of this user), `shutdown`. A message over `max_message_bytes`
closes the connection.

Undo and redo are per user (backlog 19.6): `undo {tx, base, of}` takes back the sender's own
transaction at version `of` against the current model, `redo` the sender's own undo. Both are
committed, stored and answered like a `submit`; someone else's transaction is rejected with
`not-undoable`. They work across a restart, as far back as the log is kept (see below).

## The web app's page

Every `index.html` the server sends carries `<meta name="beam-server" content="1">`. The web app asks
for a server only when it finds the marker, so the static build makes no request (bug 140). Below the
root (`/m/<id>`) the page also gets a relative `<base>`, so its assets load from the root.

## Language models

`/mcp` lets a language model work on the models of a user who gives it an access token ([`mcp.md`](../mcp.md#on-a-beam-server)).

- **What it means for your data:** contents of the models go to the provider of whatever language model a user connects. The server
  cannot see or prevent that, only `mcp = false` (`BEAM_MCP=false`) takes the endpoint away. A program with a token can still read
  the same over `/api/v1`. If your rules allow only certain providers, tell your users.
- **Proxy:** nothing to set. Each request gets one short answer; there are no streams and no sessions, so several addresses or a
  restart do not matter, except that open proposals are only in the server's memory. The proxy must pass on the
  `Authorization` header, and should not write it into its log (Caddy's leaves it out).
- **Web pages cannot use it.** A request with an `Origin` is refused unless `allowed_origins` names it. The MCP Inspector works through
  its proxy.
- **Watching:** the requests are in `beam_http_requests_total` with the route `/mcp`, changes in `beam_transactions_total`. A change
  is in the server's log as `model changed over MCP`, and its id in the history begins with `mcp-`.
- The MCP library only logs warnings, whatever `log` says. `log = "info,rmcp=trace"` shows everything it does, **with the contents of
  the models**, but never the tokens.

## Event streams behind a proxy

The [events](../api.md#events) of the API are one answer that goes on for hours. The proxy must pass on each part as it comes and
must not end a connection on which something comes every 15 seconds.

- **Caddy** (`deploy/Caddyfile`) does both without a setting: it passes on `text/event-stream` at once, also with `encode`.
- **nginx** collects answers, but not these: the server sends `X-Accel-Buffering: no` with them. Do not switch that off with
  `proxy_ignore_headers`; `proxy_read_timeout` must be longer than 15 seconds (it is 60 unless you changed it), and
  `proxy_http_version 1.1` is needed, as for the WebSocket.
- Others: switch buffering off for `/api/v1/models/*/events`. To see whether it works, run the `curl -N` of the guide through the
  proxy and change the model: the event must be there within a second.

A stream does not keep its model in memory. When the server stops, streams end at once; clients that do not take their answers get
5 seconds.

## Security headers

The server sends them itself; a proxy in front should add only HSTS (`deploy/Caddyfile` does) and must not
replace them. Why each is there: [`threat-model.md`](../architecture/threat-model.md).

- The web app: a Content Security Policy (scripts, connections, workers and frames from this server only, no
  `eval`), the same one that is in `index.html`, and `frame-ancestors 'none'` besides.
- `script-sandbox.html`, the frame jArchi scripts run in: `sandbox allow-scripts` and `X-Frame-Options: SAMEORIGIN`.
  **A proxy that sets `X-Frame-Options: DENY` or a policy of its own for all files stops the scripts.**
- Everything else (API, downloads, health): `default-src 'none'`.
- All: `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, `Cross-Origin-Opener-Policy` and
  `Cross-Origin-Resource-Policy` with `same-origin`, `Permissions-Policy` without camera, microphone, location and the like.

The web app on a plain web server has the policy in its pages. Such a server should send
`X-Frame-Options: SAMEORIGIN` or `Content-Security-Policy: frame-ancestors 'self'`: that alone cannot be said in a page.

## How the server keeps models

- One actor (task) per open model handles its messages in order; the order of transactions is
  the version.
- A transaction is written to the store before its `ack` (COLLAB-4). If writing fails, nobody
  gets an ack, the model is closed and loads again from the store.
- A snapshot (the `.archimate` file with every image) is stored every `snapshot_every`
  transactions, when the last user leaves a model and when the server stops; the first snapshot
  (the upload) and the latest three are kept.
- Loading a model = the latest snapshot plus the stored transactions after it, run again and
  compared with the stored ops; up to 1,000 transactions before the snapshot are kept so a client
  that was away can catch up.
- The SQLite database (`beam.db`, WAL mode) has the tables `users`, `former_users`, `models`,
  `grants`, `invites`, `tokens`, `transactions`, `snapshots` and `audit`; its schema version is `PRAGMA user_version`.
