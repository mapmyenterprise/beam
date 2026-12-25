# E11 · Server, operations and security

**Goal:** a Beam server a small team can run on its own machine with one container, that keeps
models safe (backups that are tested), protects them (accounts, roles, hardening) and can be
upgraded without fear. The server is optional: Beam without a server keeps working as today.

**Technology (proposed 2026-10-16, `docs/architecture/research-2026-10-16-collaboration-api-ops.md`
§D):** Rust (axum, tokio) in a new crate `beam-server` that serves the web app, the sync
WebSocket (E8), the REST API and MCP (E10); **SQLite** in WAL mode (users, models, transaction log,
snapshots, releases, images, audit log) with **Litestream** replication; PostgreSQL only if several
server instances are ever needed; one distroless, non-root container; **Caddy** in front for TLS;
argon2id passwords, then OIDC, SAML through an identity broker (Keycloak, authentik).

The measurable requirements are in `docs/requirements/non-functional.md` (NFR-OPS, NFR-SEC,
NFR-BAK, NFR-PRIV).

## Open

### 70 · Storage and migrations · NF · P2 · [~]
- SQLite (WAL): users, grants, tokens, models, transaction log, snapshots (canonical `.archimate`,
  compressed), commits/branches/releases (E9), images by SHA-256, audit log. Forward-only migrations
  (`sqlx`), an automatic backup before each migration; ops carry a schema version and models are
  re-snapshotted after a major upgrade, so new code never replays old ops.
- **Acceptance:** a transaction is stored before its `ack`; restart + replay equals the XML before;
  upgrade tests from the last two minor versions.
- **Done for the MVP (2026-12-22, PR #32, see "Done"):** users, grants, models, the transaction log and
  snapshots in SQLite (WAL) or files, forward-only migrations with a backup first, stored before ack,
  restart + replay. **Open:** tokens, commits/branches/releases (E9), images by SHA-256, the audit log
  (74), compressed snapshots, ops with a schema version and a re-snapshot after a major upgrade, upgrade
  tests from the last two minor versions (there are none before 0.3.0).

### 71 · Accounts, roles and sign-in · NF · P2 · [~]
- Step 1: local accounts (argon2id at OWASP's minimum or above), admin creates users, session
  cookie (`__Host-`, Secure, HttpOnly, SameSite=Lax, rotated at login, idle and absolute timeouts),
  login rate limits and generic errors. Step 2: OIDC (authorization code + PKCE). SAML through an
  identity broker, not in Beam. Roles per model: owner / editor / viewer; later per branch and
  folder. Personal access tokens for the API; OAuth 2.1 for remote MCP (66).
- Kept behind one interface so the sync code does not change when OIDC/SAML arrive (concept §8).
- **Step 1 done (2026-12-22, PR #32, see "Done").** Open: step 2 (OIDC), personal access tokens,
  OAuth 2.1 for remote MCP, roles per branch and folder, persistent sessions, password change and
  account removal.

### 72 · Backup and restore · NF · P2 · [~]
- Three layers: Litestream continuous replication; a nightly consistent copy of the database
  (`VACUUM INTO`) to a second target; a nightly **export of every model as `.archimate` plus its
  history** (Archi can open it even without Beam). At least one copy encrypted and immutable
  (object lock); retention 30 daily + 12 monthly.
- Restore runbook; a monthly automated restore drill (integrity check, load all models, compare
  hashes); quarterly a sample opened in real Archi.
- Targets: RPO ≤ 1 min, RTO ≤ 1 h on a single host.
- **Built 2026-12-24** (`crates/beam-server/src/backup.rs`, `docs/operations/server.md` "Backup and
  restore"): a backup every night in the server and by command, checked before it counts, with every model
  as `.archimate` and its history; retention 30 + 12; `verify-backup`; `restore`, which never overwrites a
  database that is in use and moves an older one aside; Litestream as an optional compose file; the runbook, the
  monthly drill by hand and copies elsewhere described. Tests: `crates/beam-server/tests/backup.rs`; the
  drill in the real container is a step of CI's Docker job.
  The alarm when backups fall behind: 170, done. **Open:** An encrypted, immutable copy and a second machine for the drill are the operator's part.

### 73 · Deployment and upgrades · NF · P2 · [~]
- One container image (distroless, non-root, read-only root filesystem, `/data` volume, no shell,
  `cap_drop: ALL`), a `docker-compose.yml` with Caddy (TLS, HSTS) and Litestream, the app port never
  published; documented install, upgrade and rollback (restore the pre-upgrade backup); image scan
  (Trivy or Grype) without critical findings; signed images and SBOM (81).
- **Done for the MVP (2026-12-22, PR #32, see "Done"):** the image, the compose file with Caddy,
  install / upgrade / rollback in `docs/operations/server.md`, a CI job that builds and runs the image.
  **Open:** Litestream (72), the image scan, signed images and SBOM (81), an install test on a clean VM.

### 75 · Security hardening · NF · P2 · [~] 2026-12-25
- Threat model (STRIDE) for browser, server, API and MCP; Content Security Policy for a WASM app
  (`script-src 'self' 'wasm-unsafe-eval'`, no `unsafe-eval`, `connect-src 'self'`), asserted in UI
  tests; `Origin` checked on state-changing requests and on the WebSocket upgrade; limits per
  connection (message rate and size) and a maximum model size; uploaded images restricted to raster
  types and never served as active content; OWASP ASVS 5.0 Level 2 self-assessment before 1.0;
  `SECURITY.md` with private vulnerability reporting (30).
- **Done (2026-12-25):** the policy in the page and as a header, every UI test under it (`e2e/test.ts`, `e2e/csp.spec.ts`);
  scripts in a frame without origin and network; the other response headers; limits for models, JSON bodies and connections;
  images recognised by their bytes; sign-in tries counted before they are checked; the threat model
  ([`threat-model.md`](../architecture/threat-model.md)). SVG images stay (Archi has them), as pictures only.
- **Open:** the OWASP ASVS self-assessment, before 1.0.

### 184 · Limits on disk and memory for shared models · NF · P2 · [ ]
- From the threat model (75). A signed-in user can upload any number of models, and an editor can let the log of a model grow
  without end. Both only fill the disk; a full disk stops everyone's editing. A quota per user (models, bytes) and per model
  (log), with the numbers shown to the administrator; the log cut behind old snapshots, if the history allows it.
- Up to 1,024 messages wait for a slow connection, whatever their size: count bytes too.

### 185 · Time limits for slow requests · NF · P3 · [ ]
- From the threat model (75). The server waits without end for a request's headers and body, and Caddy does so too as it is
  configured: many slow connections use up what the server can keep open. Time limits in `deploy/Caddyfile` and the server, with a
  test; large uploads over slow lines must still work.

### 137 · User management in the UI · F · P1 · [x] 2026-12-23
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** the server creates users only through REST (`POST /api/users`, story 71); without a page an
  administrator needs `curl`, so a team cannot start using Beam on its own.
- **Acceptance:** an administrator sees the users (name, admin flag, last sign-in), creates a user with
  an initial password, resets a password, disables or deletes a user (their history stays: "Former
  user #n", story 76), grants or revokes admin; everything through the existing REST API plus what is
  missing; non-admins never see the page. Server tests for the new endpoints; Playwright for the page.
- **Server side done 2026-12-22** (`crates/beam-server/tests/accounts.rs`; endpoints in
  `docs/operations/server.md`).
- **Done 2026-12-23:** **Users…** in the account menu (administrators only) in `web/src/collab/accounts.ts`; not for the own account: no reset (use Change Password), no disable, no delete. `web/e2e/accounts.spec.ts`.

### 138 · Change your own password · F · P1 · [x] 2026-12-23
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** only the administrator sets passwords today; users must be able to replace an initial or
  reset password.
- **Acceptance:** `POST /api/me/password {current, new}` (current password required, OWASP length
  rules, the same rate limit as sign-in), all other sessions of the user end; a "Change password" entry
  in the account menu; server tests and Playwright.
- **Server side done 2026-12-22** (`tests/accounts.rs`); the menu entry is open.
- **Done 2026-12-23:** **Change Password…** in the account menu (`web/src/collab/accounts.ts`); wrong password, the length rule and too many tries in words. `web/e2e/accounts.spec.ts`.

### 190 · Who read a model, in the audit log · NF · P3 · [ ]
- Found while building 74. The audit log says who took the file of a model. Opening it in the browser hands over the whole model as
  well, and so does reading it object by object over the API; today only the server's log has that (`joined`).
- **Acceptance:** an entry when a user opens a model, at most one per user, model and day, or a tab that reconnects
  all day fills the log; the same for reads over the API with the token's id. Can be switched off: for a team of
  five it may be more watching than anyone wants.

### 191 · Beam tells somebody by itself when something is wrong · F · P3 · [ ]
- Found while building 170. The warning is seen by an administrator who opens Beam; everybody else needs Prometheus.
- **Acceptance:** a web address the server calls when a backup failed or is old, when the audit log has a gap, and
  when it is good again; without names or models in it. No mail from the server itself.

### 194 · Delete a shared model from the server · F · P2 · [ ]
- Found while building 76. A model that was put on the server stays there with its whole history: nobody can delete it, also not when
  it was uploaded by mistake or names people who want to be deleted.
- **Acceptance:** an owner deletes a model after typing its name; whoever has it open is told and can keep a copy; history,
  snapshots, roles and links go, also from the free space of the database; an entry in the audit log; a restore says which
  models of the backup were deleted since, and asks nothing else of the operator than for users (76).

### 145 · Server sessions survive a restart · F · P3 · [ ]
- Found while building the MVP (2026-12-23).
- **Why:** sessions live in memory (decided 2026-12-22), so a restart signs everyone out.
- **Acceptance:** sessions stored hashed with their timeouts; server test across a restart.

## Done

| # | Story | Proof |
|---|---|---|
| 69 | Server foundation: `crates/beam-server` (axum 0.8, tokio). Serves the built web app (paths without an extension get `index.html`, missing assets 404; `nosniff`, `DENY`, `same-origin` headers), `/healthz`, `/readyz` (the store can write), configuration from a TOML file and `BEAM_*` variables with `*_FILE` secrets (argon2 cost below OWASP refused), tracing logs as text or JSON, graceful shutdown on Ctrl+C / SIGTERM (every model writes its snapshot, every connection gets `refused: shutdown`), `beam-server healthcheck` for the distroless image. One actor (tokio task) per open model owns its `sync::Authority`: loaded on demand from the latest snapshot plus the stored log, unloaded after `idle_unload_seconds` without connections (a request racing with the unload asks the next actor). Decisions 2026-12-22 | `crates/beam-server/tests/server.rs`: start on an ephemeral port, open a model, run the same `Command`s as the browser, stop (snapshot written, connection refused); unload when idle and load again with the change; web app and client routes; health, readiness, headers; the binary's health check. Unit tests for the configuration |
| 70 (MVP part) | Storage: one `Store` trait; SQLite in WAL mode (cargo feature `sqlite`; forward-only migrations by `PRAGMA user_version` with a `VACUUM INTO` backup first; a newer database refused), a file store for builds without a C compiler, a memory store for tests. A transaction is durable before its `ack`; a store failure closes the model, which loads again from the store. Snapshots every `snapshot_every` transactions, when the last user leaves and at shutdown (version 0 and the latest three kept). Load = latest snapshot + the stored transactions after it, compared with the stored ops; up to 1,000 transactions before the snapshot kept for catchup. REST upload (XML or Archi's ZIP), download (as Archi saves it), list | `tests/store.rs`: one conformance test for all three stores; restart and replay give the same XML (file and SQLite); stored before ack; no ack when the store fails; snapshots every K; migration backup and refusal of a newer database; a cut-off last log line; upload/download/list. Oracle: `tests/archi_session.rs` (three users on a model with images), the export probed in Archi 5.10 with `tests/probe-release-check.ajs`: ZIP, no load errors or warnings, ModelChecker OK, every change read back. CI job "Server (SQLite)" |
| 71 step 1 | Local accounts: argon2id (19 MiB, 2 iterations, 1 lane), the first administrator from `BEAM_ADMIN_USER` / `BEAM_ADMIN_PASSWORD_FILE`, administrators create users, sign-in and sign-out, cookie `__Host-beam` (`Secure; HttpOnly; SameSite=Lax; Path=/`, 256 bits, new at every sign-in, 30 min idle, 12 h absolute; `cookie_secure = false` for plain-HTTP development), 5 failures per account and 20 per address per minute, then `429`; one generic error for unknown user and wrong password (a dummy hash keeps the time equal). The `Authenticator` trait is all the sync and REST code see. Roles owner / editor / viewer per model (19.7): owners share (`PUT`/`DELETE /api/models/{id}/grants/{user}`), the last owner stays, administrators act as owners of every model, role changes reach open connections. `Origin` checked on the WebSocket upgrade and on changing requests. Sessions in memory (decision 2026-12-22) | `tests/auth.rs`: generic errors, account and address limits, cookie flags, rotation, sign-out on the server, development cookie, WebSocket without a session (401) or with a foreign `Origin` (403), changing requests from a foreign `Origin` (403), only admins create users, viewer submits rejected (`forbidden`), sharing and role changes on open connections; unit tests for sessions, passwords, limits and the `Origin` rule |
| 171 | Bug: after a restore, a tab that was ahead mixed two histories (reproduced: a tab at version 5, the model put back to 2 and taken to 7 by others). Every version has a mark, the id and the time of its transaction: `snapshot` and `applied` give it, `join` sends it back, and with another mark or none the server answers with the whole model. Nothing is stored for it, so it also works when Litestream or a copied folder brought the database back. An undo that waited for a change that is gone is told now, not dropped without a word | `crates/archimate-core/tests/sync_put_back.rs`; on the disk stores `store.rs` (`a_tab_open_over_a_restore_gets_the_restored_model`); in the browser `collab.spec.ts` |
| 74 | Observability and audit log. **Metrics** for Prometheus on an address of their own (`metrics_listen`, off by default), written by hand (`src/metrics.rs`): changes, refusals by code, time to store, requests by route and status, sign-ins, connections, loaded models, the last backup, size and free space; labels only from lists of ours. **Audit log** (`src/audit.rs`, `store/audit.rs`; schema 5 of `beam.db`, `audit.jsonl` and format 4 of the file store): 25 kinds of events with ids, no names, addresses or secrets; a change of access and its entry are one write, what changes nothing goes on without its entry and says so; triggers refuse changes; 365 days (`audit_keep_days`); at most 20 failed sign-ins a minute with an entry of their own. **Audit Log…** in the account menu with filters, pages and CSV, English and German. No entry for deleting a model: the server cannot. **OpenTelemetry is left out:** it is not nearly free (an SDK, an exporter, gRPC or HTTP with protobuf: dozens of crates for one process that calls no other service); the JSON log and the histogram say where time goes. Decisions 2026-12-25 | `tests/metrics.rs`, `tests/audit.rs`, `tests/store.rs` (the same rules for all three stores, migration from the schema of 0.3.0), `tests/backup.rs` (the log is in a backup and names the restore); `web/e2e/audit.spec.ts`. Measured: `cargo test --release -p beam-server --features sqlite --test audit -- --ignored --nocapture` |
| 170 | An alarm when backups fall behind: administrators get a notice when they open Beam or come back to it (failed, older than two days, or a model could not be read), and **Server Status…** with the reason and what to do; `GET /api/status`; the same as metrics, with example alert rules in `docs/operations/server.md`. A backup made by command ends the alarm. `/readyz` is unchanged. The lag of the replication is not shown: Beam cannot know it, and Litestream has metrics of its own | `src/status.rs`, `tests/metrics.rs`, `web/e2e/audit.spec.ts` |
| 76 | Privacy (GDPR). Checked every place with personal data: names were only in the table of users, except in the server's log ("user created") and, after a deletion, in the free space of `beam.db`; both closed. **Deleting a user** takes their invite links, too; "Former user #n" has the same number for everyone, also after a restore. **Export** of a user's data as JSON (`src/privacy.rs`): **Export My Data** and Users… ▸ **Export Data**, with an entry in the audit log (`userDataExported`), without secrets, contents of models and other people. **`restore` deletes again** who was deleted since the backup (`--with-deleted-users` does not), and warns when it cannot know. Logs: size limits in `docker-compose.yml`, `deploy/journald.compose.yml` for an age. The note for operators: `docs/operations/privacy.md`. Decisions 2026-12-25 | `tests/privacy.rs` (history, audit log, tokens, links; the export), `tests/store.rs`, `tests/backup.rs` (restore, traces in the files), `web/e2e/accounts.spec.ts` |
| 73 (MVP part) | `Dockerfile` (web app with WASM, server with SQLite, distroless `cc-debian13:nonroot`, UID 65532, no shell, `/data` volume, read-only root filesystem, `HEALTHCHECK` with the binary), `.dockerignore`, `docker-compose.yml` (read-only, `cap_drop: ALL`, `no-new-privileges`, admin password as a secret, published on 127.0.0.1 only; profile `tls` adds Caddy with HSTS, `deploy/Caddyfile`), `docs/operations/server.md` (install, configuration, upgrade, rollback, API) | CI job "Docker image": builds the image, runs it read-only and non-root, checks `/healthz`, `/readyz`, the web app, the session cookie, an upload, Docker's health status and the data after a restart |
