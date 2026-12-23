# E8 · Real-time collaboration

**Goal:** 2–5 people edit the same model at the same time in the browser and see each other's
changes within a fraction of a second, with presence, per-user undo and a shared history; Archi's
rules stay enforced.

**Design:** `docs/collaboration-concept.md` (decided 2026-10-14: self-hosted Docker server,
server-authoritative op log, SQLite, 2–5 editors per model, short reconnect only, username and
password first, then OIDC/SAML). **Re-checked 2026-10-16**
(`docs/architecture/research-2026-10-16-collaboration-api-ops.md` §A): keep it. CRDT libraries
(Loro, Automerge 3, yrs) matured, but a CRDT merge cannot enforce ArchiMate's rules or Archi's
delete cascades and needs a second model representation; Zero 1.0, Linear and Figma use the same
server-ordered pattern as Beam's concept. A text CRDT (yrs) only if co-typing in one
documentation field is ever needed (19.9).

**Depends on:** E7 (46 commands as data, 47 transaction log, 48 change events, 49 diff), E11
(server foundation, storage, accounts).

## Open

### 19 · Online collaboration, phases P1–P8 · F · P2 · [ ]
P0 (commands as data) is story 46 in E7. Each phase has its own tests
(`docs/collaboration-concept.md` §7).

| # | Phase | Acceptance |
|---|---|---|
| 19.1 | P1 Rebase in the core: confirmed state + pending queue, `apply_remote`, rebase of pending commands, drop with reason. **[x] Done 2026-12-22** (PR #31): `sync::SyncClient`, WASM API in `docs/architecture/collaboration-client.md` | Property tests: N simulated clients, random commands and interleavings converge to the server's model (identical XML); the conflict table of concept §3.5 as named tests. Met: `tests/sync_props.rs` (3 clients, random edits, undo, delays, disconnects, snapshots; every ack as predicted), `tests/sync_conflicts.rs`, `tests/sync_restore.rs` (a restore from the history, 24c, keeps its mark and names the server's version), `web/unit/sync.test.mjs`, scale benchmark phases |
| 19.2 | P2 Server MVP: WebSocket, one actor per model, join / snapshot / submit / ack / applied / reject (needs 69). **Done 2026-12-22 (PR #32):** `/api/models/{id}/ws` with catchup, presence (merged to 10/s), peerJoined/peerLeft, refusals, size and rate limits; undo and redo per user (19.6) | Rust integration test with two WebSocket clients: `crates/beam-server/tests/sync.rs` |
| 19.3 | P3 Web client sync: collaboration mode via `/m/<id>`, status indicator (synced / syncing / offline), discard notices. **[x] Done 2026-12-23**: `web/src/collab/`, two browsers against the real server in `web/e2e/collab-server.spec.ts` | Playwright with two browser contexts: create in A appears in B; concurrent move; delete-vs-edit shows the notice in B |
| 19.4 | P4 Persistence: transaction committed to storage before `ack`, snapshots, reload after restart (needs 70). **Done 2026-12-22 (PR #32)** | Restart and replay equals the XML before the restart (`tests/store.rs`, file and SQLite stores); oracle: Archi opens the export of a scripted multi-user session (`tests/archi_session.rs`, probed with `tests/probe-release-check.ajs`) |
| 19.5 | P5 Presence: avatars, others' selections, who is on which view, live drag preview. **[x] Done 2026-12-23**; the pointer can be hidden | Playwright two-context: B sees A's selection outline |
| 19.6 | P6 Per-user undo: undo only your own transactions, skip with a notice when impossible. **[x] Done 2026-12-23** (PR #31: `Editor::revert`, `Authority::undo/redo`, `SyncClient::undo/redo`) | Rust: undo after a concurrent delete is skipped, undo of a create cascades (met: `tests/sync_undo.rs`); Playwright: A's Ctrl+Z never touches B's change |
| 19.7 | P7 Accounts and sharing: roles owner / editor / viewer per model, invite links (needs 71). **Roles done 2026-12-22 (PR #32)**; invite links open | Viewer submits are rejected (server test, `tests/auth.rs`) |
| 19.8 | P8 History UI: transaction list with author, "view at version", restore (with 24) | Playwright |

### 85 · Comments and threads on elements and views · F · P3 · [ ]
- Decided 2026-10-14: after presence. Comments are Beam data (not in the Archi file), with
  `beamFormat`, mentions, resolve; visible in the inspector and as markers on views.

### 19.9 · Co-typing in one documentation field · F · P3 · [ ]
- Only if users ask for it. First: field presence ("Anna is editing"), last writer wins, and a
  "your text was overwritten, restore it?" notice from the history. Later: a temporary yrs text room
  per field that ends in an ordinary command (the log stays authoritative).

### 19.10 · Locks on folders or views · F · P3 · [ ]
- Lock a folder or view for a time (the server rejects commands touching it); an alternative to
  scoped branches (58) for "this part is mine for now".

### 139 · Invite links for a model · F · P1 · [x] 2026-12-23
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** the rest of 19.7: sharing works only by user name, so the owner must know every account.
- **Acceptance:** the owner creates a link with a role (editor or viewer) and an expiry (default 7
  days), copies it, sees and revokes open links; opening the link signed in grants the role once (or
  until it expires, as chosen); tokens are random, stored hashed, single-model; server tests (expired,
  revoked, wrong model, viewer cannot create) and Playwright.
- **Server side done 2026-12-22** (`crates/beam-server/tests/invites.rs`; endpoints in
  `docs/operations/server.md`); the dialog and opening a link are open.
- **Done 2026-12-23:** **Share…** per owned model in the list of shared models (`web/src/collab/sharing.ts`): people and roles, invite links (shown once, Copy, revoke); `/m/<id>#invite=<token>` is accepted after sign-in and the token removed from the address. `web/e2e/accounts.spec.ts`.

### 140 · Without a server, every page load logs a 404 for `api/me` · Bug · P1 · [x] 2026-12-23
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** the web-sync lane probes `api/me` on every load to find a server; in local-only mode (the
  static web app, GitHub Release ZIP) this logs a 404 in the console and costs a request.
- **Acceptance:** local-only mode makes no server request unless the page was opened from a server
  (e.g. a `/m/<id>` address, a configured server URL, or a marker the server injects into
  `index.html`); no console error on the static build (Playwright checks the console).
- **Done:** `beam-server` writes `<meta name="beam-server">` into the page and only then the app asks it
  (`web/e2e/collab.spec.ts`).

### 142 · Bug: a server restarted from a snapshot orders connections differently · Bug · P1 · [x] 2026-12-23
- Found while building the MVP (2026-12-23). Part of the MVP (0.3.0).
- **Why:** the property test `every_client_converges_to_the_server` (`tests/sync_props.rs`) found that after saving and loading a snapshot a connection has another index in its figure's list than in the running server (undo of a plain connection, Delete from View). An undo after a restart could put it elsewhere than the clients do.
- **Acceptance:** memory and file agree on the order; the test passes with 3,000 cases; a named regression test.

### 154 · Bug: a crafted command can set an attribute that breaks the saved file · Bug · P1 · [ ]
- Found while building 144 (2026-12-23), by reading the code. Beam's own pages never send it.
- **Why:** `Command::SetAttribute` takes any attribute name, also one XML does not allow or one that stands for a field (`id`, `source`). Someone who may edit a shared model could make its file unreadable. Patches (144) already refuse such names (`edit/patch/check.rs`).
- **Acceptance:** the command refuses what a patch refuses, locally and on the server; a test per kind of name; the attributes the UI and scripts set still work. Also check: folders nested very deep by single commands and then deleted must not exceed the JSON depth limit when the stored log is read.

## Done

The foundations are in E7; the MVP's stories are ticked above.

| # | Story | Checked by |
|---|---|---|
| 143 | Bug: undo of a property change overwrites another user's change to another property | 2026-12-23: a per-user undo takes the difference its transaction made out of the property list as it is now (added, removed, renamed, moved, another value; `edit/property_merge.rs`), on client and server alike. `sync_undo.rs` with two clients, unit tests of the merge |
| 144 | Imports, merges and script runs in a shared model | 2026-12-23: the command `applyPatch` carries the difference and is merged into the model as it is (`edit/patch.rs`), on client and server alike; per-user undo and redo; parts whose target was deleted meanwhile are left out and counted in a notice; a script no longer overwrites edits made while it ran, also in a local model. Without story 50 (a script's result stays one difference). `tests/sync_patch.rs` (two clients per kind, conflicts, alone equal to the replaced model, hostile patches), `sync_props.rs`, `beam-server/tests/patch.rs` (restart, viewer, limits), `collab.spec.ts`, `collab-server.spec.ts` |
