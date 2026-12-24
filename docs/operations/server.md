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
volume (`/data`: `beam.db` and its WAL files, backups made before a migration). The admin password
is used only while the server has no administrator; changing the file later changes nothing.

### Upgrade

1. Back up the volume while the server is stopped:
   `docker compose stop beam && docker run --rm -v beam_beam-data:/data -v "$PWD":/backup debian:stable-slim tar czf /backup/beam-data.tgz -C /data .`
2. `git pull`, then `docker compose up -d --build`.
3. A new version that changes the database schema copies the database to
   `beam.db.v<old>-<time>.bak` in the volume before it migrates (forward only).

**Rollback:** stop the server, restore the backup of step 1 (or the `.bak` the migration made, as
`beam.db`), start the previous image. A server never opens a database newer than itself; it stops
with a message instead.

Continuous replication (Litestream), nightly exports and restore drills are story 72, not built yet:
until then, back up the volume regularly.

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

## Configuration

A TOML file (`beam-server --config beam.toml` or `BEAM_CONFIG=beam.toml`), then environment
variables over it: `BEAM_` and the key in upper case. Every variable can be given as
`BEAM_<KEY>_FILE` naming a file that holds the value (Docker secrets); the file wins.

| Key | Default | Meaning |
|---|---|---|
| `listen` | `127.0.0.1:8080` (image: `0.0.0.0:8080`) | address and port |
| `data_dir` | `data` (image: `/data`) | where the store keeps its files |
| `store` | `sqlite` if built with it, else `file` | `sqlite`, `file` or `memory` (nothing kept) |
| `web_dir` | none (image: `/app/web`) | the built web app (`web/dist`); none: API only |
| `admin_user`, `admin_password` | none | the first administrator, set up at start while the server has no active administrator; give the password as `BEAM_ADMIN_PASSWORD_FILE` |
| `allowed_origins` | empty | origins allowed to open the WebSocket and send changing requests (comma-separated in the environment); empty: the `Origin` must be the host the request went to |
| `behind_proxy` | `false` | the client address is the last `X-Forwarded-For` entry (set it behind Caddy) |
| `cookie_secure` | `true` | `false` only for development over plain HTTP from another host: cookie `beam` without `Secure` instead of `__Host-beam` |
| `session_idle_minutes`, `session_absolute_hours` | 30, 12 | session timeouts |
| `snapshot_every` | 200 | a model snapshot every this many transactions (and when its last user leaves) |
| `idle_unload_seconds` | 600 | a model nobody has open is unloaded after this time |
| `max_message_bytes` | 8388608 | largest WebSocket message from a client; it limits an import into a shared model (about 260 bytes per element or relationship without documentation). The client is told and refuses a larger import before it changes anything |
| `max_upload_bytes` | 67108864 | largest `.archimate` upload |
| `submits_per_second` | 50 | commands per connection and second; more closes the connection. A message counts as one command per MB begun |
| `presence_per_second` | 10 | presence updates relayed per connection and second; the rest are merged |
| `login_failures_per_minute`, `login_failures_per_ip_per_minute` | 5, 20 | failed sign-ins before `429`; the second also for wrong access tokens |
| `api_requests_per_minute` | 600 | requests to `/api/v1` per minute and user, over all their access tokens |
| `argon2_memory_kib`, `argon2_iterations`, `argon2_parallelism` | 19456, 2, 1 | password hashing cost; below OWASP's minimum is refused |
| `log`, `log_format` | `info`, `text` (image: `json`) | log filter (`beam_server=debug,info`) and format |

`beam-server healthcheck [url]` exits 0 when `/healthz` answers (the image's health check).

## Accounts and roles

- Administrators create accounts (`POST /api/users`), reset passwords, disable or delete accounts and
  grant or revoke administrator rights. User names are lower case, 1–64 of
  `a–z 0–9 . - _ @`; passwords at least 8 characters. Passwords are stored as argon2id hashes.
- Whoever uploads a model owns it. Owners give others the role `owner`, `editor` or `viewer`;
  a model keeps at least one owner. Viewers follow every change but cannot change anything.
  **Administrators act as owners of every model** (decision 2026-12-22).
- **Disabling** an account signs the user out at once; roles and name stay, and it can be enabled
  again. **Deleting** removes the name, the password and every role; the history keeps the
  pseudonymous id, shown as "Former user #n". A model whose only owner is deleted stays with the
  administrators. The user name can then be used for somebody else, who gets a new id.
- The server keeps at least one administrator who can sign in (`409 last-admin`).
- A user changes their own password with the current one; their other sessions end, and so do their
  access tokens. The same happens when an administrator resets it.
- **Access tokens** (menu ▸ Access Tokens…) let other programs read the user's models through the
  [REST API](../api.md). A token never allows more than its user may do at that moment; it has an expiry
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
`invite-expired` 410, `invite-used` 410, `too-many-attempts` 429, `invalid-model` 422, `bad-request` 400,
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
| `GET /api/me/tokens` | signed in | the user's access tokens: `[{id, name, scopes, created, expires, lastUsed}]` (`lastUsed` to the hour, null before the first use) |
| `POST /api/me/tokens {name, days?, scopes?}` | signed in | `201` the same with `token`, which is never shown again. Defaults: 90 days, `["model:read"]`; `409 too-many-tokens` above 50 |
| `DELETE /api/me/tokens/{id}` | signed in | `204`, the token is revoked |
| `GET /api/users` | admin | all accounts: `[{id, username, name, admin, disabled, created, lastSignIn}]` (`lastSignIn`: null before the first) |
| `POST /api/users {username, password, name?, admin?}` | admin | `201` the account |
| `PATCH /api/users/{id} {name?, admin?, disabled?}` | admin | `200` the account; open connections follow at once; `409 last-admin` |
| `POST /api/users/{id}/password {password}` | admin | `204`; the user's sessions and access tokens end; not for your own account (`400`) |
| `DELETE /api/users/{id}` | admin | `204`; `409 last-admin` |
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
loaded), `storage` (the store failed; join again), `shutdown`. A message over `max_message_bytes`
closes the connection.

Undo and redo are per user (backlog 19.6): `undo {tx, base, of}` takes back the sender's own
transaction at version `of` against the current model, `redo` the sender's own undo. Both are
committed, stored and answered like a `submit`; someone else's transaction is rejected with
`not-undoable`. They work across a restart, as far back as the log is kept (see below).

## The web app's page

Every `index.html` the server sends carries `<meta name="beam-server" content="1">`. The web app asks
for a server only when it finds the marker, so the static build makes no request (bug 140). Below the
root (`/m/<id>`) the page also gets a relative `<base>`, so its assets load from the root.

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
  `grants`, `invites`, `transactions` and `snapshots`; its schema version is `PRAGMA user_version`.
