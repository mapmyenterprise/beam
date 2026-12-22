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
| 19.1 | P1 Rebase in the core: confirmed state + pending queue, `apply_remote`, rebase of pending commands, drop with reason | Property tests: N simulated clients, random commands and interleavings converge to the server's model (identical XML); the conflict table of concept §3.5 as named tests |
| 19.2 | P2 Server MVP: WebSocket, one actor per model, join / snapshot / submit / ack / applied / reject (needs 69) | Rust integration test with two WebSocket clients |
| 19.3 | P3 Web client sync: collaboration mode via `/m/<id>`, status indicator (synced / syncing / offline), discard notices | Playwright with two browser contexts: create in A appears in B; concurrent move; delete-vs-edit shows the notice in B |
| 19.4 | P4 Persistence: transaction committed to storage before `ack`, snapshots, reload after restart (needs 70) | Restart and replay equals the XML before the restart; oracle: Archi opens the export of a scripted multi-user session |
| 19.5 | P5 Presence: avatars, others' selections, who is on which view, live drag preview | Playwright two-context: B sees A's selection outline |
| 19.6 | P6 Per-user undo: undo only your own transactions, skip with a notice when impossible | Rust: undo after a concurrent delete is skipped, undo of a create cascades; Playwright: A's Ctrl+Z never touches B's change |
| 19.7 | P7 Accounts and sharing: roles owner / editor / viewer per model, invite links (needs 71) | Viewer submits are rejected (server test) |
| 19.8 | P8 History UI: transaction list with author, "view at version", restore (with 24) | Playwright |

- **19.3 state (2026-12-22, PR #33, in progress):** `web/src/collab/`: the WebSocket with backoff, sign-in page,
  shared-models list, `/m/<id>` route, status in the header and the title, notices worded from the core's, and
  `SharedSession`, which routes a shared model through the core's `SyncClient`. Waiting for collab-core's WASM binding
  (requested on PR #31) and for the server in `main`, so the two-browser tests (`e2e/collab-server.spec.ts`) can run.
- **19.5 state (2026-12-22, PR #33, in progress):** avatars, outlines with names, drag preview, pointers (can be hidden),
  tree dots, presence at most 10/s; tested against a stand-in server (`e2e/collab.spec.ts`). The two-browser test
  waits like 19.3.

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

### 139 · Invite links for a model · F · P1 · [ ]
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** the rest of 19.7: sharing works only by user name, so the owner must know every account.
- **Acceptance:** the owner creates a link with a role (editor or viewer) and an expiry (default 7
  days), copies it, sees and revokes open links; opening the link signed in grants the role once (or
  until it expires, as chosen); tokens are random, stored hashed, single-model; server tests (expired,
  revoked, wrong model, viewer cannot create) and Playwright.

### 140 · Without a server, every page load logs a 404 for `api/me` · Bug · P1 · [ ]
- Found while building the MVP lanes (2026-12-22). Part of the MVP (0.3.0).
- **Why:** the web-sync lane probes `api/me` on every load to find a server; in local-only mode (the
  static web app, GitHub Release ZIP) this logs a 404 in the console and costs a request.
- **Acceptance:** local-only mode makes no server request unless the page was opened from a server
  (e.g. a `/m/<id>` address, a configured server URL, or a marker the server injects into
  `index.html`); no console error on the static build (Playwright checks the console).
- **State (2026-12-22, PR #33):** the app asks a server only when `index.html` carries
  `<meta name="beam-server">`; tested in `web/e2e/collab.spec.ts` (no request, no console error on the static
  build). Open: `beam-server` has to write the marker, and `<base href="../">` at `/m/<id>`.

## Done

Nothing yet; see E7 for the foundations.
