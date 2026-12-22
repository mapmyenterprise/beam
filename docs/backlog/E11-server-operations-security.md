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

### 69 · Server foundation · NF · P2 · [ ]
- `crates/beam-server`: axum app serving `web/dist`, health and readiness endpoints, configuration
  (file + environment, secrets as `*_FILE`), structured logs, graceful shutdown; one actor per open
  model (loaded on demand, unloaded when idle), running `archimate-core` natively.
- **Acceptance:** integration test starts the server, opens a model, runs commands, stops; the
  same `Command` fixtures as the browser.

### 70 · Storage and migrations · NF · P2 · [ ]
- SQLite (WAL): users, grants, tokens, models, transaction log, snapshots (canonical `.archimate`,
  compressed), commits/branches/releases (E9), images by SHA-256, audit log. Forward-only migrations
  (`sqlx`), an automatic backup before each migration; ops carry a schema version and models are
  re-snapshotted after a major upgrade, so new code never replays old ops.
- **Acceptance:** a transaction is stored before its `ack`; restart + replay equals the XML before;
  upgrade tests from the last two minor versions.

### 71 · Accounts, roles and sign-in · NF · P2 · [ ]
- Step 1: local accounts (argon2id at OWASP's minimum or above), admin creates users, session
  cookie (`__Host-`, Secure, HttpOnly, SameSite=Lax, rotated at login, idle and absolute timeouts),
  login rate limits and generic errors. Step 2: OIDC (authorization code + PKCE). SAML through an
  identity broker, not in Beam. Roles per model: owner / editor / viewer; later per branch and
  folder. Personal access tokens for the API; OAuth 2.1 for remote MCP (66).
- Kept behind one interface so the sync code does not change when OIDC/SAML arrive (concept §8).

### 72 · Backup and restore · NF · P2 · [ ]
- Three layers: Litestream continuous replication; a nightly consistent copy of the database
  (`VACUUM INTO`) to a second target; a nightly **export of every model as `.archimate` plus its
  history** (Archi can open it even without Beam). At least one copy encrypted and immutable
  (object lock); retention 30 daily + 12 monthly.
- Restore runbook; a monthly automated restore drill (integrity check, load all models, compare
  hashes); quarterly a sample opened in real Archi.
- Targets: RPO ≤ 1 min, RTO ≤ 1 h on a single host.

### 73 · Deployment and upgrades · NF · P2 · [ ]
- One container image (distroless, non-root, read-only root filesystem, `/data` volume, no shell,
  `cap_drop: ALL`), a `docker-compose.yml` with Caddy (TLS, HSTS) and Litestream, the app port never
  published; documented install, upgrade and rollback (restore the pre-upgrade backup); image scan
  (Trivy or Grype) without critical findings; signed images and SBOM (81).

### 74 · Observability and audit log · NF · P2 · [ ]
- `/healthz`, `/readyz` (database writable, replication lag acceptable); metrics (transactions per
  second, latency, rejects by code, snapshot age, replication lag) for Prometheus; optional
  OpenTelemetry traces. An **audit log** separate from the model history: logins, role changes,
  tokens, exports, admin actions; append-only, kept 12 months, never secrets.

### 75 · Security hardening · NF · P2 · [ ]
- Threat model (STRIDE) for browser, server, API and MCP; Content Security Policy for a WASM app
  (`script-src 'self' 'wasm-unsafe-eval'`, no `unsafe-eval`, `connect-src 'self'`), asserted in UI
  tests; `Origin` checked on state-changing requests and on the WebSocket upgrade; limits per
  connection (message rate and size) and a maximum model size; uploaded images restricted to raster
  types and never served as active content; OWASP ASVS 5.0 Level 2 self-assessment before 1.0;
  `SECURITY.md` with private vulnerability reporting (30).

### 76 · Privacy (GDPR) · NF · P2 · [ ]
- The history stores pseudonymous user ids; names live only in the user table; erasing a user
  turns them into "Former user #n" so history stays intact; presence in memory only; IP addresses in
  logs at most 30 days; export of a user's data on request; a short privacy note for operators.

### 137 · User management in the UI · F · P1 · [ ]
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** the server creates users only through REST (`POST /api/users`, story 71); without a page an
  administrator needs `curl`, so a team cannot start using Beam on its own.
- **Acceptance:** an administrator sees the users (name, admin flag, last sign-in), creates a user with
  an initial password, resets a password, disables or deletes a user (their history stays: "Former
  user #n", story 76), grants or revokes admin; everything through the existing REST API plus what is
  missing; non-admins never see the page. Server tests for the new endpoints; Playwright for the page.

### 138 · Change your own password · F · P1 · [ ]
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** only the administrator sets passwords today; users must be able to replace an initial or
  reset password.
- **Acceptance:** `POST /api/me/password {current, new}` (current password required, OWASP length
  rules, the same rate limit as sign-in), all other sessions of the user end; a "Change password" entry
  in the account menu; server tests and Playwright.

## Done

Nothing yet. Beam runs entirely in the browser today; nothing leaves the user's machine.
