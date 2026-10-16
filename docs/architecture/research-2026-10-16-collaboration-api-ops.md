# Beam: collaboration, MCP, public API and operations: technology research

Date: 2026-10-16. This re-checks the collaboration concept of 2026-10-14
(`docs/collaboration-concept.md`) against the new goals: public API, MCP server, live
collaboration with releases and branches, and operations. Versions and dates were checked on the
web on 2026-10-16. Numbers in brackets refer to the source list at the end. "Unverified" marks
claims I found only in secondary sources or not at all.

## Recommendations at a glance

1. **Keep the server-authoritative op log.** Nothing in 2025–2026 changes the decision, and
   industry engines such as Zero 1.0 converged on the same pattern.
2. **Build branches and releases on the op log, in Rust.** A release is an immutable tagged
   snapshot. A branch is a forked op log. A merge is a semantic three-way merge applied as one
   validated transaction. Don't version folders independently, and don't use CRDTs for branching.
3. **Use one `Command` layer for everything.** UI sync, REST, MCP and scripts submit the same
   serde `Command` to the same per-model actor.
4. **Make the public API v1 REST + OpenAPI 3.1** (`utoipa`), with a transactions endpoint and an
   SSE change stream. Add webhooks later. No GraphQL or gRPC in v1.
5. **Ship MCP in phases.** Start with a stdio binary `beam-mcp` on the official Rust SDK `rmcp`,
   working on local `.archimate` files, today. Later add `/mcp` (Streamable HTTP) inside
   `beam-server`. WebMCP stays an experiment. Agent edits are labelled transactions, and
   draft branches hold risky ones.
6. **Operations:** one distroless non-root container; SQLite in WAL mode with Litestream
   (RPO ≤ 1 min); a nightly `.archimate` export as the last-resort backup; Caddy for TLS;
   argon2id accounts, then OIDC (SAML through Keycloak or authentik). Target OWASP ASVS 5.0
   Level 2.
7. **Before a server exists:** autosave plus a local op journal in OPFS with crash recovery.
   Save in place via the File System Access API on Chromium; Firefox and Safari fall back to
   download.

---

## A. Real-time sync: re-check of the 2026-10-14 decision

### A.1 Landscape

| Project | What | Licence | Latest | Maintained | Fit |
|---|---|---|---|---|---|
| Rocicorp **Zero** | Server-run "custom mutators", client rebase, Postgres replica | Apache-2.0 | 1.10.0; 1.0 ~June 2026 [18] | yes | Same pattern as Beam; product needs Postgres and TS |
| Replicache | Zero's predecessor | open source | maintenance mode [18] | fixes only | no |
| ElectricSQL | Postgres read-path sync; writes go through your API | Apache-2.0 | 1.8.1, 2026-09-07 [19] | yes | no (state is not Postgres rows) |
| PowerSync | Postgres/Mongo/MySQL ↔ client SQLite | FSL (service), Apache (SDKs) | v1.27.0, 2026-10-06 [20] | yes | no (FSL, relational) |
| Liveblocks | Hosted rooms, Yjs | server AGPL-3.0 since Feb 2026 | no production self-hosting yet [21] | yes | no |
| Convex | Reactive TS backend | FSL → Apache after 2 years | build of 2026-10-06 [22] | yes | no |
| Linear / Figma | In-house central ordering; Figma uses last-writer-wins per property | proprietary | talks/blog [23][24] | — | Reference designs |
| **Loro** | Rust CRDT: movable tree/list, text, `forkAt`, checkout, shallow snapshots, undo | MIT | crate 1.16.2 (2026-09-21), JS 1.16.4 [13] | very active | Best CRDT if ever needed |
| **Automerge** | JSON CRDT with full history, Rust core | MIT | JS 3.5.0, crate 0.12.0 (2026-09-16); 3.x uses >10× less memory [14] | active | Possible, but no need |
| Yjs / **yrs** | Text/structure CRDT; Rust port | MIT | yjs 13.6.33 (v14 beta), yrs 0.28.0 (2026-09-17) [15] | active | Text only (editor bindings) |
| Diamond types | Text CRDT (Eg-walker) | ISC/Apache | crate 1.0.0 (2022); repo active 2026-09 [16] | research | no |
| Collabs | TS CRDT framework | Apache-2.0 | last push 2025-03 [17] | dormant | no |
| Patchwork / Keyhive (Ink & Switch) | Branch/diff UX on Automerge; local-first access control | — | research; Keyhive in progress [14][25] | research | Ideas only |

### A.2 What changed, and does it matter?

- **CRDTs matured, but not where Beam needs them.** Loro has movable trees and forks, and
  Automerge fixed its memory use. Our reasons for rejecting CRDTs still hold:
  - Rules can't be enforced inside a merge.
  - Cascades would be computed on stale state.
  - Lossless XML would need a second model representation.

  With 2–5 editors and short reconnects only, offline merge (the main CRDT strength) is not
  needed.
- **The pattern is confirmed by industry.** Zero 1.0, Linear and Figma all order changes
  centrally and rebase optimistic client edits. None of these products can be adopted, because
  they assume Postgres or JS backends. Beam's state is a Rust `Model` that is written as
  `.archimate`.

**Verdict: keep option (a).**

### A.3 Hybrid for free text?

The only real CRDT case is two people typing in the same `documentation` field. A hybrid would
work like this:

- An ephemeral yrs text room per `(model, object, field)`, open only while two or more users
  focus that field.
- After 2 s idle or on blur, the server turns the merged text into an ordinary
  `SetDocumentation` command, so the op log stays authoritative. The CRDT state is never stored.

**Defer it.** Start with field presence ("Anna is editing"), last-writer-wins, and an "your text
was overwritten, restore it?" notice that uses per-object history. If users ask for more, use
yrs, which has the best editor bindings.

### A.4 Branches, releases and merge

CRDT history features such as Loro's `forkAt` and version vectors, or Automerge heads, solve
coordination without a server. Beam has a server, so a version counter per branch plus the fork
point is enough. A CRDT merge would still need ArchiMate validation and repair afterwards.
Build branches on what Beam already has instead:

| Concept | Design |
|---|---|
| **Release** | Immutable `(model, version, name, notes, sha256)` plus a stored `.archimate`. Read-only browsing, export, diff between releases. |
| **Branch** | A model row with `forked_from = (model, version)` and its own op log. Live collaboration per branch is unchanged. |
| **Merge** | A semantic three-way merge in `archimate-core`: compare the fork snapshot with both heads by stable Archi id, per object and per field. Non-conflicting changes merge automatically. Conflicts (same field, delete vs. modify) show base, ours and theirs. The result is **one** `MergeBranch` transaction: validated, undoable, in history. This reuses Beam's existing model merge. |
| **Rebase-merge** | Alternative to merge: replay the branch's commands (intents) on the target head. Conflicts appear as normal rejects. |
| **Per-folder versioning** | **Don't.** Relationships and views cross folders, so independent folder histories break referential integrity (coArchi's unresolved proxies). Offer instead: folder permissions and locks, folder-filtered merge with a dependency-closure check, and folder-scoped release exports. |
| **AI drafts** | Patchwork's best idea: suggestions are branches. MCP agents work on a draft branch, and a person reviews the diff and merges it. |

### A.5 Non-functional requirements

- A-1 With 5 editors on a 50k-object model, a remote edit is visible to others within p95 ≤ 250 ms (same region).
- A-2 One model actor handles ≥ 100 simple transactions/s on 50k objects, with server-side p99 ≤ 50 ms.
- A-3 The convergence property test (N clients, random interleavings) produces identical `.archimate` output everywhere.
- A-4 A transaction is committed to SQLite before its `ack` is sent.
- A-5 A reconnect within 5 min catches up from the op log. A cold load of a 50k-object model takes ≤ 3 s.
- A-6 A merge with 1,000 changed objects takes ≤ 5 s. The result passes `validate()` and loads in real Archi (oracle test).
- A-7 Releases are immutable and hash-checked on read. Deleting one requires admin rights and is audit-logged.

---

## B. MCP

### B.1 Status

| Item | Status 2026-10 | Notes |
|---|---|---|
| **MCP spec 2026-07-28** (previous: 2025-11-25) | stable [1] | **Stateless:** no sessions and no `initialize`; `server/discover`; `subscriptions/listen`; multi-round-trip `input_required` replaces server-initiated elicitation and sampling. Tasks moved to an extension. Lists are cacheable (`ttlMs`). Full JSON Schema 2020-12 for `inputSchema`/`outputSchema`. Roots, Sampling and Logging are deprecated. Client ID Metadata Documents (CIMD) are preferred over Dynamic Client Registration. |
| Server features | core [4] | Tools with `outputSchema` + `structuredContent`; annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`; untrusted unless the server is trusted); cursor pagination; resource links; `isError` for self-correction. |
| Authorization | core [2] | Optional. Over HTTP: OAuth 2.1 with PKCE; servers MUST publish Protected Resource Metadata (RFC 9728); RFC 8707 resource indicators; audience validation; no token passthrough; step-up via `insufficient_scope`. stdio servers take credentials from the environment. |
| **`rmcp`** (official Rust SDK) | 3.5.1, 2026-10-05, Apache-2.0 [5] | Implements 2026-07-28 and stays compatible with 2025-11-25. stdio, plus a Streamable HTTP server as a Tower service that mounts in axum. `#[tool]` macros with schemars schemas; OAuth support. Apache-2.0 is fine for MIT Beam. |
| TypeScript SDK | 1.32.1, MIT [6] | Reference implementation |
| MCP Apps extension | stable 2026-01-26 (secondary) [10] | Tools return `ui://` HTML in sandboxed iframes. Could show a live view preview in Claude. |
| **WebMCP** | W3C Community Group draft, 2026-10-15 [7]; Chrome origin trial from Chrome 149 (2026-06-09) [8]; Edge origin trial until 2026-11-17 [9] | `document.modelContext.registerTool()` (formerly `navigator.modelContext`, so feature-detect both). Not on the standards track. No signals from Firefox or Safari. |
| Keycloak as MCP authorization server | official guide [12] | CIMD is experimental behind a feature flag. RFC 8707 support is planned or experimental in 26.8 (unverified). |

**Can a browser-only Beam expose MCP tools?** Yes, through WebMCP, backed by the WASM `Editor`.
It only reaches agents inside Chromium (during the origin trial), not Claude Desktop or Claude
Code. It is cheap to add later because it uses the same tool set.

### B.2 Where it lives

1. **`beam-mcp` (stdio, now).** A Rust binary built on `rmcp` and `archimate-core` that opens
   `.archimate` files. It is useful today with Claude Code and in CI. Saves are atomic (temp file
   + rename, with a `.bak`). It refuses to save if the file changed on disk since loading (hash
   check). Every save keeps the lossless round-trip guarantee.
2. **`/mcp` in `beam-server`.** The `rmcp` service is nested in axum. A tool call becomes a
   `Command` on the **same model actor** as UI edits, with `author = user` and
   `via = "Claude for Anna"`. Agent edits show up in presence, history and undo.
3. **WebMCP:** an opt-in experiment.

### B.3 One write path

```
MCP tool ──┐                                                          ┌─► WebSocket "applied"
REST tx ───┼─► authz ─► model actor ─► Editor::execute(Command) ─► ops ─► op log ─┼─► SSE / webhooks
UI submit ─┘            (reject = same EditError JSON everywhere)                └─► MCP result
```

### B.4 Tool design for about 50k objects

Use a few tools shaped around tasks, concise output by default, ids paired with names, cursor
pagination and actionable errors. Anthropic's guidance (2025-09-11) suggests a concise/detailed
`response_format` switch and responses well under 25k tokens [11].

| Tool | Kind | Behaviour |
|---|---|---|
| `model_overview` | read | Version, counts per type, folder tree (depth 2), views. ≤ 2k tokens. |
| `search` | read | Filters on text, type, folder, property and viewpoint. 25 results by default, 100 max, with `nextCursor`. |
| `get_object` | read | Concise or detailed: properties, documentation (as a data field), relationship summary. |
| `traverse` | read | From an id: direction, relationship types, depth ≤ 3, capped number of nodes. |
| `get_view` | read | Nodes (bounds, nesting) and connections, plus a link to an SVG render. |
| `validate`, `diff` | read | Rule violations; differences between versions, releases or branches. |
| `propose_changes` | write, no effect | Takes `Command`s with temporary refs (`$new1`). Returns a changeset handle, a preview diff and the validation result. |
| `commit_changes` | write | Applies the handle as **one** labelled transaction. Large deletes require `input_required` confirmation. |
| `undo_my_transaction` | write | Only the caller's own transactions. |
| `create_draft_branch` | write | The agent works in isolation; a person merges. |

Further rules:

- Writes reference Archi ids (`id-…`), never names.
- Handles are random 128-bit values, bound to the user, and expire after 60 min. This matches
  the 2026-07-28 statelessness rules [3][4].
- Scopes are `model:read`, `model:write` and `model:admin`. `tools/list` may differ per token,
  so viewers only see read tools [4].

### B.5 MCP security

| Risk | Mitigation |
|---|---|
| **Prompt injection through model content** (imported names, documentation, properties) | Return model text only in structured data fields, never in tool descriptions. Use dry-run then commit, a cap on objects per transaction, draft branches and an audit trail. Check against the OWASP Top 10 for Agentic Applications (Dec 2025) [39]. |
| **Token passthrough** | Accept only tokens issued for Beam's canonical MCP URI, and never forward them (MUST NOT) [2][3]. |
| **Confused deputy** | Only arises when proxying third-party APIs, which Beam must not do. If Beam is its own authorization server: per-client consent, exact `redirect_uri` matching, single-use `state` [3]. |
| State-handle hijacking | Bind handles to the principal; a handle is never authentication [3]. |
| Local attacks (DNS rebinding) | Use stdio for local servers. If HTTP: bind to 127.0.0.1, check `Origin`, require a token [3]. |
| SSRF | Never fetch URLs found in model content. |

### B.6 Non-functional requirements

- B-1 Every MCP write is a `Command` on the model actor. Shared test vectors show that UI, REST and MCP accept and reject the same commands.
- B-2 No tool result exceeds 20k tokens. Lists use cursor pagination with a default page size of 25.
- B-3 `tools/list` returns tools in a fixed order, and tool descriptions contain no model data.
- B-4 Writes are dry-run by default. Handles expire after ≤ 60 min and are bound to the principal.
- B-5 Each agent transaction names the user and the client, and can be undone from the UI.
- B-6 `/mcp` rejects tokens with the wrong audience (test) and serves `/.well-known/oauth-protected-resource`.
- B-7 Limits: ≤ 60 write calls per minute per token and ≤ 500 objects per transaction (configurable).
- B-8 CI smoke tests show that clients on MCP 2026-07-28 and 2025-11-25 work (MCP Inspector, Claude Code).

---

## C. Public API

### C.1 Options

| Style | Rust tooling | Verdict |
|---|---|---|
| **REST + OpenAPI 3.1** | `utoipa` 6.0.0 (2026-09-22); `aide` 0.15.1 (2025-08, schemars-based, fewer releases); axum 0.8.9 [26] | **v1.** Universal, with code generation for clients and agents. |
| GraphQL | `async-graphql` 7.2.1 (2026-01) | Later, read-only at most. Needs query-cost limits and per-field authorization. |
| JSON-RPC | (MCP is JSON-RPC) | Inside MCP only |
| gRPC | tonic | No, it doesn't work natively in browsers |
| Change feed | SSE (axum); signed webhooks | SSE in v1, webhooks in v2 |

### C.2 Comparable tools

| Tool | API | MCP / AI |
|---|---|---|
| Ardoq | REST v2; Batch API (single create deprecated in favour of batch); webhooks | MCP technology preview since 2025-05 [27] |
| SAP LeanIX | GraphQL, REST, webhooks (partly unverified) | MCP server being extended in 2026 [28] |
| Bizzdesign Horizzon | REST APIs and connectors; a 2025 review reports export limits (unverified) [29] | AI platform "Unify" on the roadmap (unverified) |
| Sparx Pro Cloud Server | OSLC/RDF REST; commercial licence for third-party use [30] | none found |
| Archi + jArchi | In-process JS scripting; no network API | none |
| Figma | REST (mostly read) + Webhooks V2; writes through the Plugin API | Remote MCP **writes to the canvas by running Plugin-API JS** (beta) [31] |
| Miro | REST v2 + webhooks | Official MCP server, public beta 2026-02-02, OAuth 2.1 [32] |

Batched transactional writes, webhooks and an MCP server are standard by 2026. Figma's approach
of running plugin code maps onto Beam's jArchi-compatible scripts. A `run_script` tool is
possible later, but only sandboxed, dry-run first, and scoped.

### C.3 Recommendation

- **Reads:** `GET /api/v1/models`, `/models/{id}`,
  `/models/{id}/objects?type=&q=&folder=&cursor=&limit=`, `/objects/{oid}`, `/views/{vid}` (JSON
  or `.svg`), `/export?format=archimate|oef|csv`, `/transactions?since=N`.
- **Writes:** `POST /models/{id}/transactions` with `{tx, base, label, commands[], dryRun}`.
  - Success returns `{version, ops, diff}`.
  - A validation failure returns 422 as RFC 9457 problem+json with the `EditError` codes.
  - In strict mode (`If-Match`), it returns 409 when the model has moved on.
  - The `tx` id is the idempotency key.
- **Events:** `GET /models/{id}/events` as SSE, carrying the same `applied` messages as the
  WebSocket.
- **Collaboration resources:** `/branches`, `/releases`, `/merges`.
- **One schema source:** `Command`, `Op` and `EditError` derive `serde`, `utoipa::ToSchema` and
  `schemars::JsonSchema`. The schemars output feeds `rmcp`. A CI test compares the two schemas.
- **Auth:** a cookie session for the UI; scoped, expiring, hashed personal access tokens for
  scripts; OAuth 2.1 for MCP.

### C.4 Non-functional requirements

- C-1 The OpenAPI document is generated at build time and published per release. Breaking changes require `/api/v2`.
- C-2 Deprecations are announced at least 6 months ahead in `CHANGELOG.md`.
- C-3 All errors use RFC 9457 problem+json with stable codes equal to `EditError`.
- C-4 Resubmitting a `tx` id returns the original result.
- C-5 Lists are cursor-paginated (max 500). p95 read latency is ≤ 200 ms on 50k objects.
- C-6 SSE resumes from `Last-Event-ID` without gaps (connection-kill test).
- C-7 The same command fixtures pass through WebSocket, REST and MCP (contract test).

---

## D. Operations, security, backup

### D.1 Components

| Area | Option | Status 2026-10 | Use |
|---|---|---|---|
| Database | **SQLite (WAL)** | — | **v1** |
| | PostgreSQL | 18 stable; 19 in beta [38] | Only if multi-instance high availability is needed |
| Replication | **Litestream** | v0.5.17 (2026-08-31). LTX format with point-in-time restore; syncs every 1 s by default; targets S3, GCS, Azure, SFTP, WebDAV, NATS, file. **No client-side encryption in 0.5** [33] | **yes** |
| | LiteFS | beta; Fly's LiteFS Cloud was discontinued [34] | no |
| PostgreSQL backup | pgBackRest / WAL-G | pgBackRest was archived in April 2026, then revived with sponsors; 2.59.3 on 2026-10-04 [35]. WAL-G v3.0.9 [36] | if PostgreSQL is used |
| Object store | MinIO | community edition archived 2026-04 [37] | Use cloud S3, Garage (AGPL), SeaweedFS (Apache) or SFTP instead |
| Image | distroless `cc-debian13:nonroot` | UID 65532, no shell [43] | yes |
| TLS proxy | **Caddy** | v2.11.7 (2026-10-03) [42] | Default; Traefik as an alternative |
| Passwords | `argon2` (argon2id) | 0.6.0 (2026-08-27) [40] | At least m=19 MiB, t=2, p=1 (OWASP) [39] |
| Sessions | `tower-sessions` | 0.15.0 (2026-02) [40] | SQLite store |
| OIDC | `openidconnect` | 4.0.1 (2025-07) [40] | Authorization code + PKCE + nonce |
| SAML | `samael` | 0.0.22, pre-1.0 [40] | **No.** Broker SAML through Keycloak 26.8.1 or authentik 2026.8.4 [42] |
| Rate limiting | `tower_governor` | 0.8.0 (2025-08) [40] | Per IP and per user |
| Migrations | `sqlx` 0.9.0 (2026-05) / `refinery` 0.10.0 (2026-10) [40] | — | sqlx `migrate!` |
| Telemetry | `tracing` + `opentelemetry` 0.33.1 (2026-10-09) [40] | — | Optional OTLP export, Prometheus endpoint |

### D.2 Recommendations

- **Storage.**
  - One `beam.db` holds users, grants, tokens, models, snapshots, the op log, releases, assets
    and the audit log.
  - Images are stored by SHA-256 as BLOBs, so Litestream covers them. Each is ≤ 5 MB, limited to
    an allowlist of raster types, and served with `nosniff`. Uploaded SVG is never served inline.
  - Model actors load on demand and unload after 10 min idle.
- **Container.**
  - Read-only root filesystem, a `/data` volume, `cap_drop: ALL` and `no-new-privileges`.
  - Secrets come in as `*_FILE` or Docker secrets. The signing key is generated on first start.
  - The app listens only on the internal network, and forwarding headers are trusted only from
    the proxy.
- **Web security.**
  - Cookies use the `__Host-` prefix, Secure, HttpOnly and SameSite=Lax. The session id is
    rotated on login. Sessions expire after 30 min idle and 12 h absolute.
  - Check `Origin` on every state-changing request **and on the WebSocket upgrade**, to prevent
    cross-site WebSocket hijacking.
  - CSP: `default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self';
    connect-src 'self'; img-src 'self' data: blob:; object-src 'none'; base-uri 'none';
    frame-ancestors 'none'`. Never allow `unsafe-eval`. User scripts in the Worker inherit
    `connect-src`, which limits data exfiltration.
- **Limits.**
  - Login: 5 attempts per minute per account, plus a per-IP limit.
  - Per connection: 10 presence messages/s, 50 submits/s and 1 MB per message.
  - A maximum model size.
- **Audit log, separate from the op log.** Records logins, role changes, tokens, exports and
  admin actions. Append-only, kept 12 months, never contains secrets.
- **GDPR.**
  - The op log stores pseudonymous user ids, and names live only in the `users` table.
  - Erasing a user renames them to "Former user #n", so history stays intact.
  - Presence is kept in memory only, and IP addresses for ≤ 30 days.
- **Observability.**
  - Structured JSON logs.
  - `/healthz` and `/readyz` (database writable, replication lag acceptable).
  - Metrics: transactions per second, latency, rejects by code, snapshot age, Litestream lag.
- **Upgrades.**
  - Forward-only migrations, preceded by an automatic `VACUUM INTO` backup.
  - Ops carry a schema version, and every model is re-snapshotted after a major upgrade, so new
    code never replays old ops.
  - A downgrade means restoring the pre-upgrade backup.
- **Backup in three layers:**
  1. Litestream for continuous replication.
  2. A nightly `VACUUM INTO` copy to a second target.
  3. A nightly **export of every model as `.archimate` plus history JSONL**. Archi can open it
     even if Beam is gone.

  Litestream 0.5 doesn't encrypt, so use an encrypted target with object lock for at least one
  copy. **Realistic targets:** RPO ≤ 1 min, RTO ≤ 1 h on a single host.
- **Checklists.** Target **OWASP ASVS 5.0.0** (2025-05-30, about 350 requirements in 17 chapters)
  at Level 2. Also use the **OWASP Top 10:2025**, which adds A03 Supply Chain and A10 Exceptional
  Conditions, and the **Top 10 for Agentic Applications** for MCP [39].
- **Supply chain [41].**
  - `cargo-deny` 0.20.2, `cargo-audit` 0.22.2 and `npm audit` with `npm ci`.
  - CycloneDX SBOMs (`cargo-cyclonedx` 0.5.9 and the npm tool).
  - GitHub artifact attestations (Sigstore) for binaries and images.
  - Renovate or Dependabot.
  - OpenSSF Scorecard v5.6.0.
  - Actions pinned to a SHA, a least-privilege `GITHUB_TOKEN`, and `SECURITY.md` with private
    vulnerability reporting.

### D.3 Non-functional requirements

- D-1 RPO ≤ 1 min (alert when replication lag exceeds 60 s). RTO ≤ 1 h following the runbook.
- D-2 Every model is exported nightly as `.archimate` + history to a second target, with 30 daily and 12 monthly copies, at least one of them immutable.
- D-3 A restore drill runs monthly and is automated: integrity check, load all models, compare hashes. Each quarter a sample is opened in real Archi (oracle).
- D-4 The image runs non-root with a read-only root filesystem and no shell. Releases ship with no critical CVEs (Trivy or Grype gate).
- D-5 TLS goes only through the proxy, with HSTS for at least 1 year. The app port is never published.
- D-6 Passwords use argon2id at or above OWASP's minimum. Login is rate-limited and returns generic error messages.
- D-7 Session flags and timeouts follow D.2. Logout invalidates the session on the server.
- D-8 The CSP is asserted in e2e tests. A WebSocket upgrade with a foreign `Origin` is rejected.
- D-9 Auth, admin, token and export events are in the audit log, kept 12 months.
- D-10 Erasing a user pseudonymises their history within 30 days. Logs containing IPs are kept ≤ 30 days.
- D-11 Health, readiness and metrics endpoints exist, and traces can be exported through OTLP.
- D-12 CI tests upgrades from each of the last two minor versions.
- D-13 An ASVS 5.0 L2 self-assessment is in `docs/` before 1.0.
- D-14 CI fails on high or critical advisories. Every release has an SBOM and attestations. Scorecard stays ≥ 7.

---

## E. Browser persistence before a server exists

### E.1 Support (2026-10) [44]

| API | Chrome/Edge | Firefox | Safari | Use |
|---|---|---|---|---|
| IndexedDB | yes | yes | yes | Metadata, file handles |
| OPFS + `createSyncAccessHandle` (worker) | yes | 111+ | 15.2+ | Snapshots, op journal written from the WASM worker |
| `createWritable` | 86+ | 111+ | **26.0+** | Writing OPFS files from the main thread |
| `showOpenFilePicker` / `showSaveFilePicker` | 86+ (full support from 105) | **no** | **no** | Save back into the user's `.archimate` |
| `storage.persist()` | decided automatically | asks the user | decided automatically | Protection against eviction |
| Eviction | LRU under storage pressure | LRU under storage pressure | **after 7 days without user interaction** (data written by scripts) | Warn the user and remind them to back up |

### E.2 Recommendation

- **Journal and snapshot.** Each transaction is appended to an OPFS journal, and a compressed
  snapshot is written every 100 transactions or 5 min. If the app finds an unclean shutdown on
  start, it offers "Restore unsaved changes from 14:32?". The journal uses the server's op
  format, so it later becomes the reconnect queue.
- **Saving.** On Chromium, the file handle is kept in IndexedDB so Ctrl+S writes back to the same
  file (re-check `queryPermission` after reload). On Firefox and Safari, saving is a download,
  which is why autosave to OPFS is essential there.
- **Multiple tabs.** Web Locks ensure one writer per model. BroadcastChannel notifies the other
  tabs.
- **Eviction.** Call `persist()` after the first save and show usage from `estimate()`. On
  Safari, show a backup reminder. Surface `QuotaExceededError` to the user.
- **Retention.** Keep 500 transactions or 30 days per model, with at most 20 snapshots.

### E.3 Non-functional requirements

- E-1 Killing the tab loses ≤ 5 s of work. A Playwright test kills the page, reopens it, recovers and compares the XML.
- E-2 Local history covers the last 500 transactions or 30 days and can be browsed.
- E-3 Works in current Chrome, Edge, Firefox and Safari, with a download fallback where save-in-place is missing. e2e tests run per engine.
- E-4 Two tabs never write the same working copy (Web Locks test).
- E-5 The UI shows whether storage is persistent. On Safari it shows a backup reminder after 6 days.
- E-6 A quota error never drops data silently: the user sees it and can export.

---

## Sources

1. MCP changelog 2026-07-28: https://modelcontextprotocol.io/specification/2026-07-28/changelog
2. MCP authorization: https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization
3. MCP security best practices: https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices
4. MCP tools: https://modelcontextprotocol.io/specification/2026-07-28/server/tools
5. rmcp: https://crates.io/crates/rmcp, https://github.com/modelcontextprotocol/rust-sdk
6. TypeScript SDK: https://www.npmjs.com/package/@modelcontextprotocol/sdk
7. WebMCP draft: https://webmachinelearning.github.io/webmcp/
8. Chrome WebMCP origin trial: https://developer.chrome.com/blog/ai-webmcp-origin-trial
9. Edge origin trial: https://developer.microsoft.com/en-us/microsoft-edge/origin-trials/trials/0b76fe60-b266-458e-a285-04e375c0c31a
10. MCP Apps: https://blog.modelcontextprotocol.io/tags/apps/ (secondary: https://workos.com/blog/2026-01-27-mcp-apps)
11. Anthropic, Writing effective tools for agents: https://www.anthropic.com/engineering/writing-tools-for-agents
12. Keycloak MCP guide: https://www.keycloak.org/securing-apps/mcp-authz-server; versions (secondary): https://aaif.io/blog/using-keycloak-as-an-mcp-authorization-server
13. Loro: https://crates.io/crates/loro, https://github.com/loro-dev/loro/releases
14. Automerge: https://automerge.org/blog/automerge-3/, https://automerge.org/blog/2026-july/, https://crates.io/crates/automerge
15. yrs/Yjs: https://crates.io/crates/yrs, https://www.npmjs.com/package/yjs
16. Diamond types: https://github.com/josephg/diamond-types
17. Collabs: https://github.com/composablesys/collabs
18. Zero: https://zero.rocicorp.dev/docs/release-notes/1.0, https://infoq.com/news/2026/06/zero-version-1, https://www.npmjs.com/package/@rocicorp/zero; Replicache: https://replicache.dev
19. ElectricSQL: https://hex.pm/packages/electric
20. PowerSync: https://www.powersync.com/blog/powersync-open-edition-release, https://github.com/powersync-ja/powersync-service/releases
21. Liveblocks: https://liveblocks.io/blog/open-sourcing-the-liveblocks-sync-engine-and-dev-server
22. Convex: https://docs.convex.dev/self-hosting, https://github.com/get-convex/convex-backend
23. Linear: https://linear.app/now/scaling-the-linear-sync-engine
24. Figma: https://www.figma.com/blog/how-figmas-multiplayer-technology-works/
25. Ink & Switch: https://www.inkandswitch.com/patchwork/notebook/, https://www.inkandswitch.com/keyhive/notebook/01/
26. https://crates.io/crates/utoipa, https://crates.io/crates/aide, https://crates.io/crates/async-graphql, https://crates.io/crates/axum
27. Ardoq: https://developer.ardoq.com, https://help.ardoq.com/en/articles/44099-setting-up-webhooks-in-ardoq, https://help.ardoq.com/en/articles/322327-using-the-ardoq-mcp-server-technology-preview
28. SAP LeanIX: https://help.sap.com/docs/leanix/ea/sap-leanix-apis, https://updates.leanix.net/announcements/ann_ZMxatUaA13X19
29. Bizzdesign: https://bizzdesign.com/es/suite/apis-integrations, https://peerspot.com/landing/product-report-bizzdesign-horizzon
30. Sparx: https://sparxsystems.com/press/articles/pdf/sparx-systems-launches-enterprise-architect-pro-cloud-server.pdf
31. Figma MCP: https://developers.figma.com/docs/figma-mcp-server/write-to-canvas/
32. Miro MCP: https://developers.miro.com/docs/miro-mcp, https://miro.com/newsroom/miro-launches-mcp-server-to-connect-visual-collaboration-with-ai-coding/
33. Litestream: https://fly.io/blog/litestream-v050-is-here/, https://litestream.io/reference/config/, https://github.com/benbjohnson/litestream/releases
34. LiteFS: https://community.fly.io/t/what-is-the-status-of-litefs/23883
35. pgBackRest: https://lwn.net/Articles/1069951/, https://www.theregister.com/databases/2026/05/20/postgresql-backup-tool-gets-some-backup-of-its-own-after-sole-maintainer-sounds-alarm/5242822, https://github.com/pgbackrest/pgbackrest/releases
36. WAL-G: https://github.com/wal-g/wal-g/releases
37. MinIO: https://infoq.com/news/2025/12/minio-s3-api-alternatives/, https://pinggy.io/blog/minio_archived_self_hosted_s3_alternatives/
38. PostgreSQL 19 beta: https://postgresql.org/about/news/postgresql-19-beta-1-released-3313/
39. OWASP: https://owasp.org/projects/asvs, https://top10.owasp.org/2025, https://genai.owasp.org/resource/owasp-top-10-for-agentic-applications-for-2026, https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html
40. crates.io: argon2, tower-sessions, openidconnect, samael, tower_governor, sqlx, refinery, opentelemetry, cargo-audit, cargo-cyclonedx (https://crates.io/crates/<name>)
41. https://github.com/EmbarkStudios/cargo-deny/releases, https://github.com/ossf/scorecard/releases, https://docs.github.com/actions/security-guides/using-artifact-attestations-to-establish-provenance-for-builds
42. https://github.com/caddyserver/caddy/releases, https://github.com/keycloak/keycloak/releases, https://github.com/goauthentik/authentik/releases
43. distroless: https://github.com/GoogleContainerTools/distroless
44. https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria, https://caniuse.com/mdn-api_filesystemfilehandle_createsyncaccesshandle, https://caniuse.com/mdn-api_filesystemfilehandle_createwritable, https://caniuse.com/native-filesystem-api, https://developer.mozilla.org/en-US/docs/Web/API/Window/showSaveFilePicker
