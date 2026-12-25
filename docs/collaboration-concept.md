# Online collaboration: concept

Status: proposal, 2026-10-14. Nothing here is implemented yet.

**Update 2026-10-16.** Re-checked in the architecture review (`docs/architecture/review-2026-10-16.md`,
research `docs/architecture/research-2026-10-16-collaboration-api-ops.md` §A): the server-authoritative
op log stays the approach (decision D5, confirmed by the user on 2026-10-16). The phases are now backlog
stories: P0 = 46 (epic E7), P1–P8 = 19.1–19.8 (epic E8). The user now **wants git-like branches and
releases** (epic E9), so the remark in §2 "do not build our own git-style branching before we know
it's needed" is superseded: branches, releases and three-way merge are planned on the same
transaction log, with coArchi2 repositories as the git exchange instead of a Grafico bridge (§5).

## 1. Goals and scenarios

**v1 goals**

1. **Real-time co-editing.** Several people open the same model in the browser. Each one sees the
   others' edits (create, move, resize, nest, connect, rename, delete, properties, documentation)
   within about 200 ms, on any view.
2. **Presence.** Who is online, which view each person is looking at, their selection, and
   (optionally) their mouse pointer on the same view.
3. **Shared history.** Every change is a stored transaction with author, time and label, so we can
   show who changed what and restore an earlier state.
4. **Archi stays the reference.** At any time the server can produce an `.archimate` file that
   real Archi opens, and an `.archimate` file can be imported to start a session.

**Later goals (not v1)**

- Comments and threads on elements and views.
- Asynchronous work like coArchi: branches, offline edits, merge with conflict dialog.
- A bridge to existing coArchi git repositories.
- Fine-grained permissions (per folder or per view).

**Non-goals for v1**

- Offline editing that lasts longer than a short reconnect.
- Concurrent editing of the *same text field* character by character. Name, documentation and
  property values are replaced as a whole; the last write wins.
- Peer-to-peer sync without a server.

## 2. Options

| | (a) Server-authoritative op log | (b) CRDT (Yjs / Automerge) | (c) Git / coArchi-style async |
|---|---|---|---|
| Fits our `Op`/transaction model | Yes, it *is* our model | No: the model must be re-expressed as CRDT maps and lists | Partly (snapshots, not ops) |
| ArchiMate rules stay authoritative | Yes: the server runs `Rules::check` before accepting | No: CRDT merges always succeed, so an invalid relationship can appear after a merge and must be repaired afterwards | Only at merge time, by a person |
| Cascades (delete element → relationships → diagram refs) | Computed once on the server against the current state | Each peer's cascade is computed on a stale state; concurrent "connect to X" + "delete X" converges to a dangling connection | Merge conflicts or unresolved proxies (`GraficoModelImporter.resolveProxies`) |
| Lossless XML (`extra_attrs`, `extra_children`) | Untouched: state is the Rust `Model` | Every unknown attribute needs a CRDT mapping or an opaque blob | Yes (files are XML) |
| Offline | Short only (queue and resubmit) | Excellent | Excellent |
| Real time | Yes | Yes | No |
| Effort | Small: the core already has invertible ops | Large: second model representation, sync with Rust | Medium; conflict UI is hard |

**Recommendation**

- **v1: (a) a server-authoritative op log.** The server holds the model in `archimate-core`,
  orders all transactions, validates each one with the same code the browser uses (Archi's rules,
  ARM, delete cascades), and broadcasts the accepted ones. This keeps one source of truth, keeps
  Archi's rules enforced, and reuses `edit.rs` almost unchanged.
- **Later: (c) a coArchi bridge** for people who work in Archi desktop. It would import/export
  the Grafico layout from a git repository. Do not build our own git-style branching before we know
  it's needed.
- **Not (b).** CRDTs solve offline merging, which is a non-goal. They would cost us validation
  guarantees and require a second model representation. Revisit only if long offline editing
  becomes a hard requirement.

## 3. Architecture

```
 Browser (TS UI + archimate-wasm)            Server (Rust, axum + WebSocket)
 ┌──────────────────────────────┐            ┌──────────────────────────────────┐
 │ Editor (local copy)           │  submit    │ Session per model                │
 │  - confirmed state @ version N│ ─────────▶ │  - Model (archimate-core)        │
 │  - pending transactions       │            │  - version counter               │
 │  - optimistic view            │ ◀───────── │  - op log (append-only)          │
 │ Presence layer                │  broadcast │  - presence table (memory only)  │
 └──────────────────────────────┘            │ Storage: snapshots + op log      │
                                             └──────────────────────────────────┘
```

- **Server:** new crate `crates/beam-server` (axum, tokio, tokio-tungstenite through axum's
  WebSocket). It depends on `archimate-core`, so validation is literally the same code as in the
  browser. One task per open model (actor pattern): every message for a model goes through one
  queue, so ordering is trivial.
- **Client:** the existing `Editor` keeps working. A new sync layer sits between the UI's `edit()`
  helper and the WASM `ArchiModel`.

### 3.1 What goes over the wire

Today `Editor` builds a `Vec<Op>` from a command, applies it, and keeps the inverses. For sync, a
**transaction** is sent:

```jsonc
{
  "tx": "c7f1…",            // client-generated transaction id (idempotency)
  "base": 41,               // server version the client built it on
  "label": "Move",
  "command": { "type": "setBounds", "changes": [ … ] }   // see below
}
```

Send the **command (intent)**, not the primitive ops. Reason: ops capture indices and cascades
computed against the client's state. If another transaction landed in between, the server
recomputes the ops from the intent against the current state. Examples: a delete must remove
relationships created meanwhile; a nest must recompute ARM options. The command set equals the
public `Editor` API (`create_element`, `add_to_view`, `nest`, `create_connection`, `set_bounds`,
`rename`, `delete_from_view`, `delete_from_model`, plus the new documentation/property/purpose
setters). Each one is already a pure function of (model, arguments) → ops, so this needs a
`Command` enum with serde, and an `Editor::execute(Command)` that dispatches to the existing
methods.

The server then broadcasts the **resulting ops** (with new version number). Clients apply ops, not
commands, so every client ends up with exactly the server's state, without re-running rules or id
generation.

### 3.2 Protocol

| Direction | Message | Content |
|---|---|---|
| C→S | `join` | model id, auth token, last known version and its mark (for reconnect) |
| S→C | `snapshot` | full model XML + version N and its mark (on first join, if too far behind, or if the client's version is of another history) |
| S→C | `catchup` | ops for versions N+1…M (on reconnect, if the log still has them) |
| C→S | `submit` | transaction as above |
| S→C | `ack` | tx id, assigned version, resulting ops (the sender also needs them, e.g. for server-adjusted values) |
| S→C | `applied` | version, author, label, ops: broadcast to everyone else |
| S→C | `reject` | tx id, reason (`EditError` JSON, same format the UI already explains) |
| C↔S | `presence` | see §4 |

### 3.3 Client state machine

The client keeps a **confirmed model** at server version N and a queue of **pending** transactions.

- The user edits → apply locally at once (optimistic), add to pending, send `submit`.
- `applied` from someone else arrives → roll back pending (apply their inverses), apply the remote
  ops, re-run pending commands on top (*rebase*). If a re-run fails (e.g. the target is gone), drop
  it, and tell the user ("Your move of 'Order' was discarded: deleted by Anna").
- `ack` for the oldest pending → it becomes confirmed (replace the local ops with the server's ops
  if they differ).
- `reject` → roll back that transaction and the ones after it, rebase the rest, show the reason.

All of this uses the existing invertible-op machinery (`run`, inverse ops). The new code is the
queue and the rebase loop.

### 3.4 Ids

`IdGen` already produces Archi-style ids (`id-` + 32 hex) from a seed. With crypto-random seeds
per client, a 128-bit collision is practically impossible. The server still rejects a transaction
that would insert an existing id (cheap check in `InsertItem`/`InsertObject`/`InsertConnection`),
so a collision becomes a rejected edit, never a corrupted model.

### 3.5 Ordering and conflict cases

The server applies transactions one at a time in arrival order (total order = version number).
Every command is re-validated against the current state. Resolutions:

| Case | Resolution |
|---|---|
| Two people move/resize the same object | Last write wins (both are `SetBounds`). The loser sees the object jump; acceptable, as in Google Slides. |
| Two people rename / edit documentation / edit the same property | Last write wins per field. Properties: the command names the property by index **and** its old key/value; if that entry changed meanwhile, the server rejects and the client shows the current value. |
| A deletes element X, B edits X (rename, properties, move a diagram object of X) | B's command fails with `not-found` → rejected, B's local edit rolled back with a notice. |
| A deletes X, B creates a connection to X | Rejected (`not-found`). |
| A deletes X, B had already connected to X (B first) | A's delete is recomputed on the server and includes B's new relationship in the cascade. Delete is an intent, so this is correct, and it's why we send commands. |
| B nests into container P, A deletes P meanwhile | `nest` fails (`invalid-parent` / `not-found`) → rejected. |
| B nests into P while A moves P | Both succeed; nesting uses coordinates relative to P, so B's object moves with P. |
| Relationship rule violated because of a concurrent change (e.g. A changes something that makes B's new relationship invalid) | Today element types are immutable, so `Rules::check` only depends on source/target type, and it can't flip. If "change element type" is added later, the server rejects the transaction that would *create* the invalid state. Existing invalid relationships are reported by `validate()` as today. |
| Junction rules (mixed relationship types on a junction) | Checked on the server against the current state, so two concurrent connections that are each valid alone but invalid together → the second is rejected. |
| An import, a merge or a script run meets a model that changed meanwhile (story 144) | One command that carries the difference; each part is merged into the current model, parts whose target is gone are left out and counted. Table in `docs/architecture/collaboration-client.md`, "Patches". |
| Folder/view structure (future: create/move folders) | Same pattern: intent re-validated, missing parent → reject. |

### 3.6 Undo and redo with several users

- Undo affects **only your own transactions**: Ctrl+Z undoes *your* last change, never someone
  else's.
- An undo is sent as a new transaction: the command `undo { tx }`. The server computes the inverse
  ops of that transaction **against the current state** and applies them only if they still make
  sense:
  - An inverse `SetBounds`/`SetName`/`SetProperties` is applied if the object still exists. It
    overwrites later changes by others to the same field; accept that, it's what Figma does too.
  - An inverse that references something deleted meanwhile (e.g. undo "Move" of an object that
    Bob deleted) fails → the undo is skipped and the user sees a notice ("Can't undo Move: 'Order'
    was deleted by Bob").
  - Undo of a create whose object other users have since connected to: the inverse removal must
    cascade, so for creates the server turns "undo" into `delete_from_model` on the created ids,
    which brings the normal cascade.
- Redo is the same with the forward ops.
- Per-user undo stacks live on the client (list of own confirmed tx ids). The server keeps the
  inverses in the op log so it can compute them.
- "Dirty" changes meaning: with a server there is no local save. The title shows the connection
  state instead (synced / syncing / offline).

## 4. Presence

Not part of the op log, never persisted, sent at most about 10 times per second per client:

```jsonc
{ "type": "presence", "user": "u42", "name": "Anna", "color": "#e11d48",
  "view": "id-…", "selection": ["id-…"], "pointer": [512, 230] }
```

- The server keeps the latest presence per connection in memory and broadcasts changes to the
  other users in the same model. On disconnect, it broadcasts `left`.
- UI: avatars in the header; colored outlines on objects others have selected; optional named
  pointer on the same view; a dot next to views in the model tree that others have open.
- During a drag, the *preview* can go through presence too (`dragging: { ids, dx, dy }`), so others
  see the move live before it is committed. That's cheap, since the canvas already draws previews.

## 5. Persistence and interop

- **Storage:** per model, a snapshot plus an append-only op log.
  - Snapshot = `to_archimate_xml(model)`, i.e. a real `.archimate` file, lossless (roundtrip test
    already enforces it). Written every K transactions (e.g. 200) and when the last user leaves.
  - Op log = rows `(version, tx id, author, time, label, ops JSON, inverse ops JSON)`. `Op` needs
    serde derives (`Item`, `DiagramObject` etc. are already `Serialize`; add `Deserialize`).
  - Backend: SQLite to start (one file, no ops burden), Postgres later if multi-instance.
  - Load = latest snapshot + replay ops after it.
- **History / restore:** "show model at version N" = snapshot before N + replay. "Restore" is a new
  transaction that sets the model back (big but simple: a replace-model command), so restore itself
  can be undone.
- **Import:** upload an `.archimate` → new collaborative model (version 0 snapshot).
- **Export:** download the current snapshot. Archi opens it; the oracle test `probe-model-info.ajs`
  can check this in CI.
- **coArchi bridge (later):** coArchi writes each object as its own XML file in a git repo.
  Folders become directories with `folder.xml`, and every element, relationship and view becomes
  `<Class>_<id>.xml` (`grafico/GraficoModelExporter.java` l.174–199, constants in
  `grafico/IGraficoConstants.java`: `model/`, `images/`, `folder.xml`). Merge conflicts are
  resolved per file by picking *ours* or *theirs* (`merge/MergeConflictHandler.java` l.99–121),
  and dangling references after a merge are collected as unresolved proxies
  (`grafico/GraficoModelImporter.java` l.130–138, 205+). Since a whole view is one file, two
  people editing the same view always conflict there. That is exactly the case real-time
  collaboration solves. A bridge would be: server exports a Grafico tree and commits to a
  branch (`beam`), and imports commits from Archi users as a single "Import from git"
  transaction. Two-way sync is the expensive part; one-way publish to git is a good first step.

## 6. Auth, permissions, offline

- **Auth:** OIDC login (e.g. GitHub or Google, or the company IdP) on the server; the WebSocket
  `join` carries a short-lived token. No passwords stored by us.
- **Permissions v1:** per model: `owner`, `editor`, `viewer`. Viewers get the same stream but
  `submit` is rejected. Share via invite link or email.
- **Later:** lock a view (Archi has `Lockable` on diagram objects) or a folder; the server rejects
  commands touching locked items.
- **Reconnect:** the client sends `join` with its last version. The server replies with `catchup`
  if the log has the ops, else with `snapshot`. Pending local transactions are resubmitted with
  their original `tx` ids, so the server ignores duplicates (idempotency).
- **Offline:** v1 queues edits for short outages (say under 5 minutes) and shows "offline, N
  changes waiting". Longer offline work is the coArchi/branch use case and comes later.
- **Local-only mode stays.** Opening a file without a server works exactly as today; collaboration
  is an extra mode, not a requirement.

## 7. Phased plan

Each phase is small and has its own tests.

| Phase | Deliverable | Tests |
|---|---|---|
| **P0 Commands as data** | `Command` enum (serde) mirroring the `Editor` API; `Editor::execute(Command) -> Result<Vec<Op>, EditError>`; `Op` gets `Deserialize`. No network yet. | Rust: every existing oracle test also run through `execute` with a JSON round trip of the command. |
| **P1 Rebase in the core** | `Editor` with confirmed state + pending queue; `apply_remote(ops)`, rebase of pending commands, drop-with-reason. | Rust property tests (proptest): N simulated clients, random commands, random interleavings → all clients converge to the server model (compare XML). Conflict table (§3.5) as named unit tests. |
| **P2 Server MVP** | `crates/beam-server`: axum, WebSocket, one actor per model, in-memory, join/snapshot/submit/ack/applied/reject. Static serving of `web/dist`. | Rust integration test with two WebSocket clients. |
| **P3 Web client sync** | Sync layer in `web/src` (collab mode when opened via `/m/<id>`), status indicator, discard notices. | Playwright with **two browser contexts** on the same model: create in A appears in B; concurrent move; delete-vs-edit shows the notice in B. Screenshots of both. |
| **P4 Persistence** | SQLite snapshots + op log, reload after server restart, import/export. | Rust: restart server and replay equals pre-restart XML. **Oracle**: export after a scripted multi-user session and load it in real Archi (`probe-model-info.ajs`). |
| **P5 Presence** | Avatars, remote selections, view indicators, live drag preview. | Playwright two-context: B sees A's selection outline. |
| **P6 Multi-user undo** | Own-transaction undo via server, skip-with-notice. | Rust: undo after a concurrent delete is skipped; undo of create cascades. Playwright: A's Ctrl+Z never touches B's change. |
| **P7 Auth & sharing** | OIDC, roles, invite links. | Server tests for rejected viewer submits. |
| **P8 History UI** | Per-transaction log with author, "view at version", restore. | Playwright. |
| **Later** | Comments; coArchi one-way publish; locks; longer offline. | – |

P0 and P1 are pure `archimate-core` work, testable with `cargo test`, and useful even without a
server: P0 also gives us scripted edits and macro recording for free.

## 8. Decisions (2026-10-14)

The open questions were answered by the product owner:

| # | Question | Decision | Consequence |
|---|---|---|---|
| 1 | Hosting | **Self-hosted, Docker image** on the team's own server | Ship one container (server + built web app + SQLite volume); no multi-tenancy, no billing |
| 2 | Concurrent editors per model | **2–5** | One actor (task) per model on one server process is enough; no sharding |
| 3 | Archi desktop in parallel | **No, everyone moves to Beam** | coArchi bridge stays a late, optional phase; interop via `.archimate` import/export/merge (already in Beam) |
| 4 | Login | **Username + password for the test phases; OIDC/SAML later** | P2 = local accounts (argon2 password hashes, session cookie, admin creates users); keep auth behind one interface so OIDC/SAML can be added without touching the sync code |
| 5 | Comments | **Later** | Not in v1; own phase after presence |
| 6 | Offline | **Short reconnect only** | Client queues unacknowledged transactions and resends after reconnect (rebased on the server's newer version); no long-running offline mode |

## 9. Change history per object (requested 2026-10-14)

Every element, relationship, view and folder gets its own history: who changed what, when, and
the value before and after. Design:

- **Source of truth is the op log.** Every undo step in Beam already is a transaction of
  invertible ops (`crates/archimate-core/src/edit.rs`). With P0 (commands as data) each committed
  transaction is recorded as `{ seq, time, author, command, ops: [...] }`; each op names the
  object ids it touches, so a per-object history is an index over the log, not a second store.
- **Storage:** JSON next to the model (`<model>.history.json`, the transaction log export with
  `beamFormat`; built in story 24), so the `.archimate` file stays exactly what Archi expects. Later the same records are
  kept per object (`history/<id>.json`) to distribute them (server, git) without one big file.
- **Use in the UI:** a "History" tab in the inspector per object (field-level before/after,
  author, time, jump to the version), "show the view as it was", restore a value.
- **Use for conflict resolution:** the history gives the common base for a three-way merge per
  field: two clients changing different fields of one element both win; the same field changed
  twice is a real conflict shown with both values and the base. The server's ordering (§3.5) stays
  authoritative; history makes the outcome explainable and reversible.
- **Import/merge:** the model importer and CSV/OEF imports write one history record per object
  they add or change, so imported changes are traceable too.
