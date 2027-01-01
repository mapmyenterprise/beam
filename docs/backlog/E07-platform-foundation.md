# E7 · Platform foundation (core architecture)

**Goal:** one clean path for every change, from the UI, scripts, imports, the API, MCP and other
collaborators: a change is a **command** (data), validated by the core, applied as invertible
**ops**, recorded in a **transaction log** with author and time, announced as a **change event**.
Plus the indexes and persistence that big models and a server need.

**Why now:** features so far were built on a single-user, single-model, in-memory editor. That
works, but the coming epics (E8 collaboration, E9 versioning, E10 API/MCP, E5 queries) all need
the same foundations. Building them first keeps each later epic small. Review with measurements:
`docs/architecture/review-2026-10-16.md`.

Order: 50, 51, 52 (done); 54 and 55 alongside, one module per commit.

## Open

### 54 · Responsive at 50,000 objects · NF · P2 · [~]
- **Why:** each edit rebuilt the whole model tree with one inline SVG icon per row, validated the
  whole model and re-rendered the view; a selection change or a drag frame rebuilt the whole SVG.
- **Acceptance:** with the generated 50k benchmark model (80): an edit is visible in under 100 ms,
  selection in under 50 ms, a drag frame under 16 ms on a mid-range laptop.
- **Built 2026-12-23, the tree in parts:** the core serves shallow rows (`src/tree.rs`: all folders, a
  folder's concepts and views, single rows, the rows a change affects). `web/src/tree-data.ts` (no
  DOM) loads a folder's rows when they are first needed, sorts them in Archi's order and patches
  them change by change. `web/src/model-tree.ts` draws them as before, but a long folder, or any
  folder of a model with more than 2,000 concepts and views, is filled when it is opened, and only
  the rows near the shown part are in the page (`row-chunks.ts`, also for the search results).
  Folders with more than 1,000 rows start closed. Selection, keys, ranges, drag and drop and
  Find/Replace ask the data, not the page.
- **Change events** say what a change can affect (`ChangeInfo`: `rows`, `rules`, `keys`, `texts`): rows,
  validation and property keys are refreshed only then. The tree is read again for more than 500
  rows, a reloaded shared model, or when a folder has a label expression.
- **Canvas:** views, the inspector, label expressions and viewpoint greying use the index (45); a
  selection does not ask the core for the view again; figures that did not change keep their SVG
  elements, also while dragging.
- **Measured 2026-12-23**, large model, `npm run bench`, before → after: open 10.9 → 1.5–2.8 s (4.3 s
  once, on a throttled processor right after the build), select 0.94 s → 40–56 ms, rename 7.4 s →
  16–24 ms (60 ms once), drop 7.2 s → 32–56 ms, drag frame 0.52 s → 5 ms median, slowest 7–14 ms
  (script and layout), reload from autosave 11.6 → 1.2 s (2.3 s once).
- **Left:** the first selection after opening is not reliably under 50 ms (later ones take 32–40 ms):
  about half is the first run of the inspector and SVG code, the rest layout and the wait for the
  next frame. Opening is mostly reading the file (0.5–0.7 s) and writing the working copy for
  autosave (0.35 s). Connections are drawn anew on every selection and drag frame.
- **Tests:** `tests/tree_rows.rs` (the parts equal the whole tree for every fixture and after 3,600
  random commands; what a change names is enough; views and inspector are the same with and without
  the index), `web/unit/tree-data.test.mjs` (1,800 random commands with undo and redo against the
  sorted whole tree), `web/e2e/large-tree.spec.ts` (6,000 rows: scrolling, reveal, ranges, keys,
  rename, undo, drag, search, Find/Replace).

### 220 · Ids with as much randomness as Archi's · NF · P2 · [ ]
- **Why:** Beam's ids look like Archi's (`id-` + 32 hex digits) but hold less randomness. Archi's `UUIDFactory` takes a
  random UUID (122 random bits) for each object. Beam's `IdGen` (`edit.rs`) derives all ids from one state of 64 bits, and
  in a shared model each command starts from a state below 2^53 with bit 0 set (`fresh_state` in `edit/collab.rs`), so 52 bits.
  Fine for one model. Over many models it gets tight: among a million commands that create objects in shared models, the chance that
  two start from the same state, and so give the same ids, is about 1 in 10,000; among ten million about 1 %. Ids that are given stay,
  so sooner is better.
- **Acceptance:** the generator's state and every seed have 128 bits, in the browser, `beam`, the server and the imports; the
  format of ids stays; the same state still gives the same ids (replay of the log, `execute_with_ids`, pending commands);
  logs, autosaves and server databases written before still open.
- **Mind:** the state travels between browser and server and is stored in the log as a JSON number (`ids: u64` in
  `edit/log.rs` and `sync/client.rs`), hence the limit of 2^53. 128 bits need a text there: a new version of the
  protocol and of the stored format (`beamFormat`, `docs/DECISIONS.md` "Format versions"). Ids of repaired files (`ids.rs`)
  come from the file's content on purpose and stay as they are.

### 55 · Split `main.ts` into modules · NF · P2 · [ ]
- **Why:** 2,626 lines with about 33 module-level variables mix canvas interaction, tree, menus,
  files, tabs, keyboard and layout; several models (53) and the sync layer need per-document state.
- **Acceptance:** `canvas/` (pointer, snap, zoom, preview), `tree.ts`, `menus.ts`, `files.ts`,
  `keyboard.ts`, `layout.ts`, each taking an `AppContext` with the session and a `DocumentState`
  instead of globals; moved one module per commit with all UI tests green.

## Done

| # | Story | Proof |
|---|---|---|
| 50 | Script results as changes (2026-12-24; was "as commands"). The worker compares its copy with the model it started from and posts only that patch (`Editor::changes`); the page makes it as one transaction with one undo step, merged into the model as it is by the mechanism of story 144 (`Editor::apply_changes`), in a shared model as `applyPatch`. **Acceptance corrected:** the commands themselves are not recorded, because the net difference merges better and is smaller (`docs/DECISIONS.md`). What the worker sends is checked: at most 64 MB, only operations a diff makes, all or nothing. On the large model the page is held up for 0–0.5 s at the end of a run instead of 2.3–4 s | `tests/sync_patch.rs` (edit and deletion meanwhile, undo and redo, history, hostile patches, nesting), the random tests with `common/mod.rs` `step`, `scripts.spec.ts` (oracle scripts, edits meanwhile, stopped run, forged messages), `collab.spec.ts`, `collab-server.spec.ts`; `bench/wasm.mjs` |
| 52 | Autosave and a local model library (decision 2026-10-24). Every opened model is a working copy in IndexedDB: a base with every loaded image (`archive::save_with_all_images`, WASM `workingCopyBytes`) and a journal of the logged transactions after it, one JSON entry each (`transactionsSince`; text, because `ids` can exceed 2^53), written 0.5–2 s after a change and when the page is hidden or left; a new base after 500 entries. `Editor::restore(base, base_version, log, saved, seed)` replays it: model, log (ids, times, authors), undo and redo, and the save point come back; an undo of a transaction before the base applies its logged ops (the model then counts as unsaved); new ids get a fresh seed, since an import in the log used ids the restored generator would repeat. `web/src/autosave.ts` (no DOM) keeps the copy in step with the `ModelSession`; `autosave-browser.ts` has the IndexedDB store and one Web Lock per copy. A reload of the tab (F5, language switch, tab crash, the "Reload" after an internal error) reopens its copy with its tabs, zoom and scroll; a new tab offers the newest unsaved copy no tab holds; **Recent ▾** lists the copies (unsaved kept, clean ones the newest per file, at most 10) and Clear List removes them; a copy another tab has open cannot be opened or removed there. A full storage (or another write error) stops autosave with a message, the model stays and can be saved. `Autosaved` next to Save. The "leave page?" prompt stays for unsaved files | `tests/restore.rs` (exact restore of model, log and stacks; a later base with an undo across it; the save point; fresh ids after an import, checked failing without the reseed; a gap refused; every image kept); `web/unit/autosave.test.mjs` (reload with undo and redo, edits before the first write, a new base, saved state, a copy another tab holds, a full storage, the library, the copy before a panic); `e2e/autosave.spec.ts` (a crashed tab via Chromium's `Page.crash`, reload and language switch with tabs, two tabs, full storage, Recent): Chromium and Firefox here, WebKit in CI (needs Ubuntu libraries); 110 UI tests; browser benchmark on the large model: last edit kept 0.17 s after it, a restore 6.8 s (opening the file 6.3 s) |
| 91 | Bug: every refresh measured the model tree's icons row by row (found 2026-10-16 by the browser benchmark, 80). `fitIcons` read an icon's bounds and then wrote its viewBox, row after row, so the browser laid the page out again for every row: quadratic in the tree size. With 5,000 elements an edit took 3.9 s to show and the 50k model did not open within 10 minutes. Now all reads come first, then all writes, and bounds are cached per type | `bench/browser.spec.ts` at 5,000 elements: open 4.1 → 0.95 s, rename 3.9 → 0.54 s, drop 3.9 → 0.65 s; the 50k model opens in 7.7 s; 105 UI tests unchanged |
| 51 | Typed WASM boundary: TypeScript types generated from the Rust ones with `ts-rs` (optional core feature `ts`, no WASM dependency) into `web/src/generated/`: commands, outcomes, edit errors and violations, change info, the transaction log, render data, the inspector, clipboard and model types; `web/src/commands.ts`, `render.ts` and `inspector.ts` use them instead of hand-written copies; CI regenerates them and fails if they changed. `ModelSession.dispatch` returns `{ ok, value }` or `{ ok: false, error }` with the typed `EditError` (or `invalid-command`, `broken`). `console_error_panic_hook`; a Rust panic (`RuntimeError`) stops editing, tells the listeners once (`broken`), and the UI offers to save a copy and reload (autosave, 52, will offer the last saved state). The `no-unsafe-*` lint rules are on for the UI code (off only for the jArchi runtime's script values and the tests) | `web/unit/session.test.mjs` (typed refusals, an invalid command, a panic stops editing and is reported once); `tests/commands.rs` checks the generated union; lint clean with the rules on; 105 UI tests. Open: method results of the WASM class are still cast once at the call site (`as RenderView`) |
| 49 | Model diff and patch: `crates/archimate-core/src/edit/diff.rs`, `diff(a, b) -> Vec<Op>` and `patch(model, ops)`. Matched by id; changed identity (type, shown concept, folder kind) = removed and inserted; five steps on a working copy that applies each op at once (removals of the top-most missing parts; folders and items, figures, connections placed top-down as in `b`; fields by walking both trees side by side), lists that already match are skipped. Fine ops where they reproduce `b` exactly, else the whole list (`SetAttrs`, `SetExtraChildren`); new ops `MoveItem`, `MoveFolder`, `SetTargetConnections`, `SetAttrs`, `SetExtraChildren`, `SetImage`, `SetModelVersion`; folders can be inserted into and removed from the model itself. CSV import, model merge and script runs (`replace_with`) now commit their difference: `Op::ReplaceModel` and its two model copies per step are gone (PERF-8). Found and fixed on the way: deleting a figure left its connections' ids in their targets' `targetConnections` (hidden in the file, the writer skips them) | `tests/diff.rs`: `patch(a, diff(a, b)) == b` (whole model, `PartialEq`, and XML) for 360 pairs from random editor sessions in both directions, a restructured tree, the CSV importer's result; a rename is exactly one op; checked by hand that two deliberately broken steps make it fail. All oracle tests unchanged; 105 UI tests. Large model: a script result with one change is committed in 0.34 s natively |
| 48 | One change funnel: `web/src/session.ts`, a `ModelSession` without DOM that owns the open model, its file name, version and image URLs, and offers `open`, `dispatch`, `undo`, `redo`, `change` (for imports, merges and script runs until 49/50), `markSaved` and `subscribe`. After every change it reads from the core what was logged (`Editor::changes_since`, WASM `changesSince`: `{ seq, kind, label, touched }`, the touched ids taken from each transaction's ops and inverses) and tells its listeners. All six paths that bypassed `edit()` go through it: undo/redo, scripts, CSV import, model merge, Generate View, open/new. `refresh()` is a listener; opening a model resets the UI in the same listener. A remote change (E8) will arrive the same way | `web/unit/session.test.mjs` (Node's test runner, no browser: order, kinds, labels, touched ids, refused commands, opening another model); `tests/transaction_log.rs` `changes_name_the_touched_ids_for_listeners`; 105 UI tests; CI runs `npm run test:unit` |
| 47 | Transaction log: `crates/archimate-core/src/edit/log.rs`. Every committed change is a `LoggedTransaction { seq, id, time, author, label, kind (do, undo, redo, replace), command, of, ids, ops, inverse }`; undo and redo are logged too, so the log alone replays every state; the model's version is the last `seq`. A `do` records the id generator state it started from, so re-executing its command gives the same ids (moved here from 46). Export as JSON with `beamFormat` 1 (`beam-transaction-log`), read back with `LogFile::from_json` (newer formats refused). Replay by ops (`replay_ops`) or by commands (`Editor::replay`). The core has no clock: the editor takes a clock function (WASM: `Date.now`) and an author (a local name until 71). The undo stack and the log share the inverse ops; large op parts are boxed (an op 344 → 80 bytes, a log entry 464 → 160). WASM: `version()`, `setAuthor()`, `exportLog()`. Not yet: a UI for it (24), keeping it across reloads (52); a replacement (import, script) logs two whole models until 49/50 | `tests/transaction_log.rs` (order, kinds, author and time, unique ids; replay by ops and by commands with another seed gives the same XML and ops; JSON export and read-back, newer format refused; size guard); 105 UI tests; benchmarks within budget (native create 4–6 µs, WASM 8–45 µs on average, p99 under 3.5 ms) |
| 46 | Commands as data (collaboration P0): `crates/archimate-core/src/edit/command.rs` with a `Command` enum (47 types, JSON `{ "type": "setBounds", … }`, fields in camelCase), `Editor::execute(Command) -> Result<Outcome, EditError>`, `Outcome` (nothing, id, ids, created pairs); `Op` serialisable. The typed methods (`rename`, `create_element`, …) build a command and execute it, so every caller and test takes the same path; debug builds send every command through JSON and back. One gesture is one command (`setFeature` takes several ids: a label expression for a multi-selection is one undo step). Property commands may name the entry the sender saw (`expected`); if it changed meanwhile the command is refused (`changed`). WASM `execute`; the UI's 45 edit call sites use `dispatch(command)` with the TypeScript union in `web/src/commands.ts` (generated types follow in 51). Not in it: imports, merges and script runs still replace the whole model (49, 50) | `tests/commands.rs` (wire format, outcomes, one undo step for several figures, refused stale property edit, JSON errors, every command type round-trips and is listed in `commands.ts`); all oracle tests now run through `execute` with the JSON round trip; 105 UI tests; scale benchmark unchanged |
| 45 | Model index: fast lookups at any size. `crates/archimate-core/src/index.rs`: every id with its container and a self-repairing position hint, relationships by source and target, diagram components by the concept they show; kept by the editor beside its model and updated by every op. The rules, the delete cascade, reconnect, ARM, nesting, layout, clipboard and the WASM `validate` read it. Folder entries are boxed (`Item`), so inserting or removing in a folder of 50,000 entries moves pointers. Measured on the large model (native, release): 50,000 elements + 50,000 relationships in 0.33 s (before: 20 ms per relationship, 500 s for 25,000); a delete with cascade 0.17 ms, undo 0.04 ms, redo 0.10 ms; one command 2–6 µs. Still walking the model: the inspector, search, analysis and the Visualiser (stories 54, 84) | `tests/index.rs` (5,400 random commands with undo/redo on three fixtures: the index equals a fresh one after every step, lookups agree with a walk; checked by hand that two deliberately broken updates make it fail); all oracle tests unchanged; `examples/scale.rs` (story 80) |
| 44 | Bug: a script run that changed the model dropped the archive images (found 2026-10-16 in the review: the script's result is read from XML, which has no images, so Save wrote plain XML). Fixed 2026-10-16: replacing the whole model keeps the current images (`Editor::replace_with`); the UI's image cache is rebuilt whenever the set of images changes | `tests/archive.rs` `replacing_the_model_from_xml_keeps_the_images`; `scripts.spec.ts` "a script run keeps the model's images" (shown, saved in the ZIP, after undo) |

Existing strengths this epic builds on: all state lives in the Rust `Editor`; every
change already is a transaction of invertible ops with one undo stack; the core has no WASM or JS
dependencies (it runs unchanged on a server); lossless I/O is tested by round trips.
