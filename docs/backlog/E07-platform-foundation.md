# E7 · Platform foundation (core architecture)

**Goal:** one clean path for every change, from the UI, scripts, imports, the API, MCP and other
collaborators: a change is a **command** (data), validated by the core, applied as invertible
**ops**, recorded in a **transaction log** with author and time, announced as a **change event**.
Plus the indexes and persistence that big models and a server need.

**Why now:** features so far were built on a single-user, single-model, in-memory editor. That
works, but the coming epics (E8 collaboration, E9 versioning, E10 API/MCP, E5 queries) all need
the same foundations. Building them first keeps each later epic small. Review with measurements:
`docs/architecture/review-2026-10-16.md`.

Order: 44 → 45 → 46 → 47 → 48 → 49 → 50 → 51 → 52; 54 and 55 alongside, one module per commit.

## Open

### 44 · Bug: a script run that changes the model drops the archive images · Bug · P1 · [ ]
- **Found:** 2026-10-16 (review). `replaceWithXml` builds the script's result from XML, which has no
  images (`Model.images` is not part of the XML, `model.rs:35`). The canvas keeps showing cached
  images, but **Save writes the file without them** (`archive.rs::save`). Undo restores them.
- **Acceptance:** a Rust test: open an archive model, replace it with a script result, save, the
  images are still in the ZIP; UI test with `specializations.archimate`; the blob cache is rebuilt
  after any whole-model replacement and its undo.

### 45 · Model index: fast lookups at any size · NF · P1 · [ ]
- **Why:** lookups walk the folder tree, and some commands build a full index per call
  (`Rules::new`). Measured 2026-10-16 (release build, native): 25,000 elements created in 84 ms,
  but **25,000 relationships in 500 s** (20 ms each); 1,000 renames 0.33 s. In the browser it is
  slower. Bulk edits from imports, scripts, the API and MCP need this to be linear.
- **Acceptance:** an id → location index in the core kept current by every op (`apply`), checked
  against a full rebuild in tests (property test over random command sequences); `Rules`, `common`,
  `element`, `object_mut`, `common_mut` use it; benchmark (80): 50,000 elements + 50,000
  relationships created one command at a time in under 2 s natively, one command under 1 ms.

### 46 · Commands as data (collaboration P0) · NF · P1 · [ ]
- **Why:** the UI changes the model through closures (`edit(fn)` in `main.ts`, 44 call sites, about
  38 different calls). Nothing can be sent to a server, replayed, recorded or offered as an API.
- **Acceptance:**
  - A `Command` enum (serde) in the core mirroring the `Editor` API; `Editor::execute(Command) ->
    Result<Outcome, EditError>`; `Op` gets `Serialize`/`Deserialize`.
  - Design rules: one gesture = one command (list-taking commands, e.g. a label expression for a
    multi-selection is one step, not N); creates carry client-generated ids so a replay is
    deterministic; property commands name the old key/value besides the index (concept §3.5).
  - The UI calls `dispatch(command)`; the 44 call sites move over mechanically.
  - Every existing oracle test also runs through `execute` with a JSON round trip of the command.
- **Links:** `docs/collaboration-concept.md` §3.1, §7 P0.

### 47 · Transaction log with author, time and version · NF · P1 · [ ]
- **Why:** history (24), sync (E8), versioning (E9) and audit need to know who changed what, when,
  and in which order.
- **Acceptance:** every committed transaction gets `{ seq, id, time, author, label, command, ops,
  inverse ops }`; the model gets a version counter (caches and the graph index key on it); the log
  can be exported and replayed (replay of the log on the start model gives the same XML).
  Author is a local name until accounts exist (71).

### 48 · One change funnel with change events · NF · P1 · [ ]
- **Why:** six UI paths change the model outside `edit()` (undo/redo, scripts, CSV import, model
  merge, Generate View, open/new), and every change triggers a full refresh (`refresh()`, about 10
  WASM calls that each copy the model or a view).
- **Acceptance:** a `ModelSession` (TypeScript, no DOM) owns the `ArchiModel`, file name, image URLs
  and version, and offers `dispatch`, `undo`, `redo`, `replace` and `subscribe(changes)`; all six
  paths go through it; the core reports touched ids and kinds per transaction; `refresh()` becomes
  a subscriber. A remote change (E8) later arrives through the same event.

### 49 · Model diff and patch in the core · NF · P1 · [ ]
- **Why:** imports, merges and script runs replace the whole model (`Op::ReplaceModel`): history
  and sync see one opaque step, the undo stack keeps a full copy of the model per step, and
  conflicts cannot be shown. Diff is also the engine of import with review (61), compare (59) and
  three-way merge (60).
- **Acceptance:** `diff(a, b) -> Vec<Op>` covering folders, concepts, properties (ordered list with
  duplicate keys), views (objects, bounds, nesting, connections, styles), profiles and images;
  property test `apply(diff(a, b), a) == b` with the round-trip XML compare; CSV import and model
  merge commit fine-grained ops instead of `ReplaceModel` and still give Archi's result (oracle
  tests unchanged).

### 50 · Script results as commands · NF · P2 · [ ]
- **Why:** a script run sends the whole model to a worker and back as XML; edits the user makes
  while it runs are silently overwritten; history sees one opaque step.
- **Acceptance:** the jArchi runtime records the commands it executes (the `ScriptModel` interface
  already lists every write) and posts `{ commands, baseVersion }`; the main thread replays them as
  one transaction, rebasing if the model moved meanwhile (the same mechanism as E8); the oracle
  scripts in `scripts.spec.ts` keep passing.

### 51 · Typed WASM boundary, typed errors, panic hook · NF · P1 · [ ]
- **Why:** the boundary is untyped (`any`; 59 casts onto hand-written mirrors in `main.ts`), so a
  change in Rust is not caught by the TypeScript compiler; a Rust panic leaves the model unusable
  without notice.
- **Acceptance:** TS types generated from Rust (`tsify` or `ts-rs`) for commands, errors, change
  events, render data and the inspector; `dispatch` returns `{ ok, value } | { ok: false, error }`;
  `console_error_panic_hook`; a panic stops editing and offers the last autosave (52).

### 52 · Autosave and a local model library · F · P2 · [ ]
- **Why:** a reload, a crash or a language switch loses the model and its unsaved edits today; the
  only guard is the browser's "leave page?" prompt.
- **Acceptance:** models kept in the browser (IndexedDB or OPFS) with file name, open tabs and the
  transaction log since the last save, in an envelope with `beamFormat`; restore after a reload or
  crash; a list of recent models; storage quota handled with a message; works in Chromium, Firefox
  and Safari.

### 54 · Responsive at 50,000 objects · NF · P2 · [ ]
- **Why:** each edit rebuilds the whole model tree with one inline SVG icon per row and measures
  each icon (`palette.ts`), validates the whole model and re-renders the view; a selection change
  or a drag frame rebuilds the whole SVG.
- **Acceptance:** with the generated 50k benchmark model (80): an edit is visible in under 100 ms,
  selection in under 50 ms, a drag frame under 16 ms on a mid-range laptop; achieved by incremental
  refresh driven by change events (48), a lazily built and virtualised tree, one cached icon per
  type, validation and property keys only when relevant, keyed SVG patching on the canvas.

### 55 · Split `main.ts` into modules · NF · P2 · [ ]
- **Why:** 2,626 lines with about 33 module-level variables mix canvas interaction, tree, menus,
  files, tabs, keyboard and layout; several models (53) and the sync layer need per-document state.
- **Acceptance:** `canvas/` (pointer, snap, zoom, preview), `tree.ts`, `menus.ts`, `files.ts`,
  `keyboard.ts`, `layout.ts`, each taking an `AppContext` with the session and a `DocumentState`
  instead of globals; moved one module per commit with all UI tests green.

## Done

Nothing yet. Existing strengths this epic builds on: all state lives in the Rust `Editor`; every
change already is a transaction of invertible ops with one undo stack; the core has no WASM or JS
dependencies (it runs unchanged on a server); lossless I/O is tested by round trips.
