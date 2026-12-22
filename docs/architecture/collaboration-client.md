# Live collaboration: the client (sync core and WASM API)

Date: 2026-12-22. Backlog 19.1 (rebase in the core) and 19.6 (per-user undo), for the web-sync lane
(19.3) and the server (19.2). Design: `docs/collaboration-concept.md` §3.3–§3.6 and §6. Code:
`crates/archimate-core/src/sync/client.rs` (`SyncClient`), `src/edit/collab.rs` (the editor's
primitives), `src/sync.rs` (wire format, `Authority`), WASM methods in `crates/archimate-wasm`.
Tests: `crates/archimate-core/tests/sync_props.rs` (property tests), `sync_conflicts.rs`
(concept §3.5 row by row), `sync_undo.rs`, `sync_restore.rs`, `web/unit/sync.test.mjs` (the WASM API in Node).

## The model on the client

The `ArchiModel` keeps one model: the server's **confirmed** version N plus the user's own
**pending** transactions on top, all in the editor's transaction log. Nothing is copied per
message: a rebase steps back over the pending transactions with their inverse ops, applies the
server's ops and runs the pending commands again.

- **Local edit**: runs at once, as today (`session.dispatch` → `execute`); the UI sees it through
  `changesSince` as before. `syncFlush()` then finds it in the log and returns the `submit` to send,
  with the command and the id-generator state it ran with. The server runs it with the same state,
  so its ops (ids included) equal the client's and the ack just confirms them.
- **Someone else's change** (`applied`): roll back pending, apply, run pending again with their
  first id state (the ids the UI shows stay). A pending change that fails now is dropped with a
  notice (`discarded`, who deleted what).
- **`ack`**: the oldest pending change is confirmed (its ops are compared with the server's; if they
  ever differed, the server's would replace them).
- **`reject`**: that change is rolled back, the rest rebased, a notice (`rejected`).
- **Undo / redo** are per user (§3.6): `undo()` reverts the user's own newest change against the
  current model (the server runs the same code): fields are set back even over a later change by
  someone else; what the change created is deleted with Archi's cascade (also what others attached
  to it); what it deleted comes back only if everything it refers to still exists, else the undo is
  skipped with a notice (`undoSkipped`: "Can't undo Move: 'Order' was deleted by Bob"). An undo of a
  change that is still pending is applied at once but sent after that change's ack.
- **Restore from the history** (24c) is an ordinary command (`restore`) and shared like any other.
  `applied` carries `restores`, so every client's history shows "restored in version N". The version
  it names (`reverts`) is always one of the server's when it is sent: a restore of an own change
  that is still pending follows that change by its transaction id through rebases and waits for its
  ack. If that change is dropped or refused, so is the restore (`discarded`, `invalid-restore`).
- **Not shareable yet**: imports, merges and script runs replace the whole model; in a shared model
  `replaceWithXml`, `importCsv` and `importModel` throw, and anything else that is not a command is
  taken back by `syncFlush` with an `unsupported` notice.

## State machine

```
                 syncJoin()                 snapshot / catchup
  ┌─────────┐ ─────────────▶ ┌─────────┐ ──────────────────────▶ ┌────────────────────┐
  │ offline │                │ joining │                         │ synced ⇄ syncing   │
  └─────────┘ ◀───────────── └─────────┘ ◀─────────────────────  │ (pending = 0 / >0) │
       ▲      syncDisconnected()            syncDisconnected()   └────────────────────┘
       │                                                                   │ lost message or ops
       │  syncDisconnected(), then syncJoin() (asks for what is needed)    ▼ that do not apply
       └─────────────────────────────────────────────────────────── ┌────────┐
                                                                     │ resync │
                                                                     └────────┘
```

`status` is one of `offline`, `joining`, `synced`, `syncing`, `resync`. Edits are allowed in every
state; they wait while offline and are sent again (same transaction ids) after the next join. In
`resync` the model stops following the server: close the socket and join again (`syncJoin` then asks
for a snapshot when the local model went wrong, else for a catchup). It never happened in the tests;
it means a lost message or a bug.

## WASM API (`ArchiModel`)

All messages cross as JSON **text**, exactly what goes over the WebSocket (no number rounding).

| Call | When | Returns |
|---|---|---|
| `ArchiModel.forCollaboration(seed: bigint)` | opening `/m/<id>` | an empty shared model; the server's `snapshot` fills it |
| `isShared()` | | `boolean` |
| `syncJoin(modelId)` | on every new connection, first message | the `join` JSON to send |
| `syncReceive(text)` | for every server message | `SyncReport` |
| `syncFlush()` | after every local change (dispatch, undo, redo) | `SyncReport` |
| `syncDisconnected()` | socket closed | – |
| `syncState()` | any time | `SyncState` `{ status, version, pending }` |
| `undo()` / `redo()` / `history()` | as today | per user in a shared model; `history().dirty` is always `false` |

`SyncReport` (generated type `web/src/generated/SyncReport.ts`):

- `send: string[]`: send each, in order, now (empty unless connected and joined).
- `change: ChangeInfo | null`: what the message changed, as **one** event: `seq` is the model's
  version afterwards, `touched` everything rolled back, applied or run again, `kind`/`label` those of
  the server's transaction (`undo` with the label when only an own change was taken back). Emit it
  through the session's listeners like a local change and set the session's version to `seq`. The
  version can go **down** (a rejected pending change taken back), and the entries above the
  confirmed version are rewritten by a rebase, so after a report do not use `changesSince` with an
  older version. For the same reason, read an object's history again after a report: a `restore`
  command taken from it earlier may name a pending version that is someone else's change now (also
  after the question for an older change was open for a while).
- `reload: boolean`: a snapshot replaced the whole model: refresh everything as after opening a
  model (`change` is then `null`); the model's version is `model.version()`.
- `notices: Notice[]`: `{ kind: discarded | rejected | undoSkipped | redoSkipped | unsupported, tx,
  label, error: EditError, subject: string | null, by: string | null }`. `subject` is the name of the
  object the error names (a figure is named after its element), `by` the user id of whoever deleted
  it (map it to a display name with the peer list). Word them with `t()`, e.g. "Your {label} of
  '{subject}' was discarded: deleted by {by}".
- `status: SyncState`.

Presence and peers (`joined`, `peerJoined`, `peerLeft`, `presence`, `refused`) pass through
`syncReceive` without effect on the model (`joined` sets the author for the log); the web lane reads
them from the same JSON for the avatars.

A typical loop:

```ts
const model = ArchiModel.forCollaboration(seed);
const ws = new WebSocket(url);
ws.onopen = () => ws.send(model.syncJoin(modelId));
ws.onmessage = (e) => apply(model.syncReceive(e.data));
ws.onclose = () => { model.syncDisconnected(); /* reconnect later, then syncJoin again */ };
// after session.dispatch / undo / redo:
apply(model.syncFlush());

function apply(r: SyncReport) {
  for (const m of r.send) ws.send(m);
  if (r.reload) session.reopen(); else if (r.change) session.remote(r.change);
  r.notices.forEach(showNotice);
  showStatus(r.status);
}
```

## For the server (19.2)

`Authority::handle(author, &ClientMsg) -> Option<Answer>`: `answer.reply()` to the sender (`ack`
or `reject`), `answer.broadcast()` to everyone else **who has joined** (none for a refusal or a
resend). After `joined`, always send `authority.join(version)` (a `catchup`, or a `snapshot` when
the log does not reach back). `submit` carries `ids` since 0.3.0; `handle` and `submit_with_ids` use
it. A server that keeps its log over a restart must also keep which transaction ids it committed
(`Authority` remembers them in memory), or a resend after the restart would be applied twice.

## Limits

- Imports, merges and script runs in a shared model (they need a command that carries ops).
- The per-user undo history before a snapshot is gone (the log restarts at the snapshot).
- Property lists, kept attributes and features are replaced as a whole by an undo; two users
  editing different properties of one object can overwrite each other on undo (concept §3.6).
