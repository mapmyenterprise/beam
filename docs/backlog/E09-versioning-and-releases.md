# E9 · Versioning, history and release management

**Goal:** see who changed what and when for every object; freeze **releases** of a model; work
on **branches** (alternative or future states, scoped to parts of the model) and merge them back
with a three-way merge that shows conflicts and never produces an invalid model; stay compatible
with Archi's `.archimate` and with coArchi2 repositories.

**Technology (proposed 2026-10-16, `docs/architecture/review-2026-10-16.md` §6,
`docs/architecture/research-2026-10-16-graph-query-versioning.md` §C, §D):** built into Beam on the
transaction log (47), not on a separate versioned database (TerminusDB, Dolt) or CRDT history:
- a **commit graph** like git: `Commit { id, parents, author, time, message, tree }`, where the tree
  maps each object id to a hash of its canonical form, so comparing two commits costs only the
  changed objects; the transaction log between commits holds the fine-grained edits; full
  snapshots (the `.archimate` XML) at releases and every N commits;
- **branch** = a movable named pointer; **release** = an immutable tag with metadata;
- **per-folder versioning = scoped branches**: a branch can be limited to folders and views; a
  merge back applies the scoped changes plus the relationships and view references they need.
  Folders are not versioned as independent repositories, because relationships and views cross
  folders by design (they would dangle at every merge). Ardoq's Scenarios and Sparx EA's package
  baselines scope the branch or baseline the same way inside one repository;
- three-way merge in the core (browser preview and server use the same code), validated with
  Archi's rules after every merge;
- interop: any branch can be exported or mirrored as a **coArchi2** git repository (Archi's
  `model.archimate` + `images/`), which also gives a plain-git backup.

## Open

### Restoring from the history: rules (analysis 2026-10-24, accepted by the user 2026-12-22)
The user's concern: restoring single values can have unintended consequences when other changes
depend on them (rollback); it must be consistent in itself. State of story 24 (`restore_command` in
`crates/archimate-core/src/edit/history.rs`): **Restore** is offered for single field values (name,
documentation, purpose, viewpoint, note text, bounds, attribute, feature, one property) of an object
that still exists and holds another value; not for structure (created, deleted, folder, ends,
bendpoints, nesting). It runs as a new logged, undoable command. Gaps: it is offered on **every**
change, so restoring an older one silently overwrites all later changes of the same field (24c);
the old change gets no mark; a single field can be picked out of a change that touched many
objects (Arrange, script, import), which yields a state that never existed.

The rules (decision row in `docs/DECISIONS.md`, 2026-12-22):

| Case | Allowed? | Behaviour |
|---|---|---|
| Newest change of a field | yes | New change "Restore …"; the old one is marked "restored in version N" |
| Older change, the field changed again later | with confirmation | The dialog lists what is overwritten ("11 later changes to Name") |
| Revert a whole change (all its fields) | only if no later change touched the same objects | Otherwise refused with the reason (24d) |
| Bring back a deleted element | later | Only with its relationships and figures, and only if their other ends still exist (24g) |
| Revert "created" (= delete) | no, not from the history | The normal Delete with its questions |
| One field of a change that touched many objects | no | Only the whole change (24d) |

Principle: **the log is never changed**; a restore is always a new, ordinary change that names the
version it reverts (stored in the log, so also in `Save History…`).

**State 2026-12-22:** the rules for single values are built (24c, in the Done table); reverting a
whole change (24d) and bringing back a deleted element (24g) are open.

Facts for the retention stories (state 2026-10-24): the log holds every change since the file was
opened; the browser copy (52) keeps the whole journal as long as the copy exists (unsaved copies
always, clean ones the newest per file, at most 10; **Recent ▾ → Clear List** removes them; the
browser may evict storage). The `.archimate` file holds no history; opening it again starts a new
one (24b). There is no "delete history" and no switch: undo, redo and autosave run on the same log,
so the log itself cannot be turned off, only keeping it beyond the session. There is one log per
model; the History tab is a per-object view of it, and **Save History…** already saves the whole log.

### 24d · Revert a whole change (rollback) with a conflict check · F · P2 · [ ]
- **Why:** an Arrange, a script run or an import must be taken back as one, not field by field, and
  not only by undoing everything after it.
- **Acceptance:** "Revert this change" on an entry applies its inverse ops as one new transaction
  when no later transaction touched the same objects; otherwise it is refused and the conflicting
  versions are listed; the model is valid afterwards (Archi's rules); marked as in 24c.

### 24e · The model's whole change log as a view · F · P2 · [ ]
- **Why:** the History tab shows one object; reviewing a session or finding who changed what across
  the model needs the whole log.
- **Acceptance:** a view (tab or editor tab) lists every transaction of the model, newest first, with
  the same filter and search as the History tab plus author and time range; an entry links to its
  objects; Save History… from there.

### 24f · Keeping and deleting the history · F · P3 · [ ]
- **Why:** the user asked how long changes stay, whether they can be deleted, switched on and off.
- **Acceptance:** a setting how long the browser keeps the history (all, since the last save, none
  beyond the session); "Delete history" for a model (keeps the model, drops the journal before now,
  with confirmation); the size of the history shown in Recent ▾. The log for undo/redo stays.

### 24g · Bring back a deleted element from the history · F · P3 · [ ]
- **Why:** a deleted element is gone with its relationships and figures; the history knows them.
- **Acceptance:** "Bring back" on a Deleted entry recreates the element, its relationships and its
  figures as one new change, only those whose other ends still exist (the rest is reported); same
  ids where free.

### 181 · The history of a shared model from before it was opened · F · P2 · [ ]
- **Why:** the History tab of a shared model begins with the version the browser got when it opened the model. The server has
  every transaction since the upload. Who comes in the morning does not see what an import did at night (65), and cannot take it
  back with **Undo Whole Change**.
- **Acceptance:** the History tab also shows the older changes to the object, loaded from the server in pages, with their authors;
  the user's own ones that can be undone as a whole can be undone from there; a large history does not hold up opening the model.

### 24b · History across reopening a file; load a saved history · F · P3 · [ ]
- **Why:** the history (24) starts when a model is opened from a file; opening the same file again
  starts a new one, and a saved `<model>.history.json` cannot be read back yet.
- **Acceptance:** Open offers the history file next to the model (or the working copy of the same
  file) and shows its entries before the new ones, read-only; a history that does not belong to the
  model (other model id, or the model differs from the log's end state) is refused with a message.

### 56b · Releases of a shared model on the server · F · P2 · [ ]
- **Why:** 56 keeps releases in one browser. A team needs the approved state on the server, the same for everyone on the
  model. In a shared model the Releases tab says that this does not exist yet, makes no new release and does not restore.
- **Acceptance:** owners and editors create a release of the state the server has at a version; everybody on the model lists,
  opens, compares and exports it; status and notes with who and when; who may approve, retire and delete is decided; the others
  see a new release without a reload; restore as one patch (144), refused with a message when it is larger than the server
  takes; part of the backup. The releases a user has in the browser can be moved to the server.
- **Size (looked at in 56):** a table (a schema migration), the `Store` trait with its three stores and their conformance test,
  REST routes with permissions, a message to the open clients, and storage limits, since a release is a whole file.

### 56c · Releases limited to folders and views · F · P3 · [ ]
- **Why:** 56 always keeps the whole model. A board often approves one domain or a set of views.
- **Acceptance:** a scope of folders and views is stored with the release and shown; Compare and Restore keep to it. Restoring a
  part needs the relationships and view references that cross its edge, the same question as scoped branches (58): after its
  design spike.

### 158 · Take releases along in one file · F · P3 · [ ]
- **Why:** releases (56) live in one browser. Export writes one `.archimate` file per release, without its status dates and
  notes, and such a file cannot become a release again.
- **Acceptance:** "Export All…" writes one ZIP with the files and what is known about each release (`beamFormat`); reading it back
  adds the ones that are missing, tells which are there already, and removes nothing; a ZIP of another model is refused.

### 57 · Branches and merge back · F · P3 · [ ]
- **Why:** alternative futures and projects ("what if we replace CRM?") are worked out in parallel
  without disturbing the main model, then merged or dropped.
- **Acceptance:** create a branch from any commit or release, switch between branches, see what a
  branch changed (59), merge it into another branch with the three-way merge (60), delete it.
  One model, several branches; permissions per branch later (71).

### 58 · Scoped branches (versioning per folder) · F · P3 · [ ]
- **Why:** the user wants to version parts of the model (e.g. one domain's folder) separately and
  merge them back.
- **Acceptance:** a branch declares a scope (folder subtrees and views); edits outside the scope are
  flagged or blocked; merge back applies only scoped changes plus the relationships and view
  references they need, and reports relationships that cross the scope boundary.
- **First a design spike** with the user's real use case (who owns which folder, how often merged,
  what crosses folders).

### 59b · A comparison as a readable report · F · P3 · [ ]
- **Why:** 59 exports the changes as CSV, for a spreadsheet; a board or a reviewer without Beam wants a page to read.
- **Acceptance:** "Export Report…" in the Compare tab writes one HTML file (texts escaped, images inside): the two
  states, the counts, the changes by folder with before and after, and each changed view side by side with its marks.

### 59c · Compare with a model from the server · F · P3 · [ ]
- **Why:** 59 compares with files and with the state since the model was opened. For a shared model the server knows
  older states (its log and snapshots) and other models.
- **Acceptance:** the Compare tab offers the versions the server still has and the user's other shared models;
  permissions as for opening them.

### 60 · Three-way merge engine and conflict review · NF · P2 · [~]
- **Why:** shared by branches (57, 58), import with review (61), coArchi2 interop (22) and long
  reconnects in collaboration.
- **Acceptance:** `merge(base, ours, theirs)` in the core returns the merged ops and a list of
  conflicts by kind: update/update (real; same change on both sides resolves itself),
  delete/update, delete/use (a new reference to something deleted on the other side; never produce
  a dangling reference), move/move, add/add duplicate (suggested by the matcher of 61), order (info
  only), and **validity after merge** (Archi's relationship rules, nesting, junctions, folder
  cycles; re-checked with `Rules` and the validator). A review UI resolves them per object, per
  field or per kind; documentation can be merged line by line (`diffy`). Property tests with
  random concurrent edits.
- **Done (2026-12-24), the engine and its use in `beam`:** `merge(base, ours, theirs, decisions)` in
  `crates/archimate-core/src/merge3.rs` gives the merged model, the patch from ours to it and the conflicts, each with a
  stable id, the three values, a default and what was chosen. Decisions by conflict, object, kind or all; any set of them gives a
  valid model. Design in `docs/DECISIONS.md`. `beam merge3`, also as Git's merge driver (`docs/cli.md`). Proof:
  `tests/merge3.rs` (each kind both ways), `tests/merge3_random.rs` (random edits on both sides, damaged and mangled files),
  `crates/beam-cli/tests/merge3.rs` (with a real Git), a merged model loaded and saved again by Archi without a difference
  (`tests/probe-resave.ajs`).
- **Left:** the review in the browser (177) and texts line by line (176). Two things are not looked at: references inside
  sketches and canvases, which Beam only keeps, and similar names of what both sides added.

### 176 · Merge texts line by line · F · P3 · [ ]
- **Why:** two people who write in different paragraphs of one documentation have a conflict today (60).
- **Acceptance:** documentation, purpose and notes that both sides changed are merged line by line; only lines both changed are a
  conflict, with the default for those lines alone. Swapped sides give the same text where there is no conflict. Bounded work for
  long texts. Decide then whether `diffy` is worth a dependency.

### 177 · Merge review: decide the conflicts of a three-way merge in the browser · F · P2 · [~]
- **Why:** `beam merge3` lists conflicts on the command line; most users want to see both versions and choose.
- **Done, step 1 (2026-12-25):** Import ▾ **Merge Versions…**: the open model, another version as a file, and the state both were made
  from (a file, a release, the model as opened or last saved). What both changed is asked by kind, with the value before and on both
  sides; decided one by one, for an object, a kind or everywhere, the last click counts; likely duplicates are offered as one. "What
  Comes In" is the list of the comparison. One undo step, also in a shared model; if somebody changes that meanwhile, it is merged
  again and only what is another question now is asked again. A worker merges (`merge-worker.ts`), the page is `merge-review.ts`, the
  decisions are `merge-decisions.ts`. A merge begun with `beam merge3` is finished from the three versions (`docs/cli.md`).
  Tests: `unit/merge-decisions.test.mjs` (with the real core), `e2e/merge-review.spec.ts`, `bench/browser.spec.ts` (PERF-11).
- **Left, step 2:** a preview of the views in the review, side by side with `compare-views.ts`: the result is only in the worker, so the
  drawing and the images of the other version have to come from there; from a question to the view it is about. The base from any
  entry of the History tab. Decisions already made with `beam merge3 --choose`, read from its `--json` list (the ids of the
  conflicts are the same; the merged file alone has neither the list nor the other two versions).

### 206 · Merging large models faster · NF · P3 · [ ]
- **Why:** a merge of the large model (50,000 elements) takes 3 to 5 s in WASM, and every decision is a whole new merge. The page is not
  blocked, but the result of a decision is seen late (measured with 177).
- **Acceptance:** a decision on the large model is merged in < 1 s, for example by keeping the three lists between two merges; the results
  stay the same (`merge3_random.rs`).

## Done

| # | Story | Proof |
|---|---|---|
| 24 | Change history per object (decision 2026-10-24). Read from the transaction log, nothing stored twice: `Editor::object_history(id)` (`crates/archimate-core/src/edit/history.rs`) pairs each op with its inverse and reports, newest first, who, when, the kind (do, undo, redo, replace) and each field change with before and after: created, deleted, added to or removed from a folder, name, documentation, purpose, viewpoint, note text, properties per key, attributes, features, bounds, bendpoints, source and target, folder (also a move in the tree, which is a remove and insert), parent figure, specializations, images, version. A view lists the changes to its figures and connections, deleted ones included (found through the log's insert ops); unnamed objects show their type. Each change carries the command that restores the value before while the object holds another value. `Editor::model_at(seq)` applies the inverses to a copy ("show the view as it was", WASM `renderViewAt`). The autosave journal now keeps every transaction; `Editor::restore` keeps those before the base as history. UI: **History** tab beside Analysis, **Restore**, **Show View as It Was** (the changed figure selected), **Save History…** (`<model>.history.json`, the log export with `beamFormat` 1). Found on the way: a new base skipped the journal entries written since the last write (harmless while they were deleted) | `tests/history.rs` (fields with before and after, author, time and order; restore of a name and of one property among others, nothing to restore once equal or deleted; a view with a figure moved and deleted, its type and the view as it was, `model_at(0)` equals the opened file; a folder's added and removed items and a move in the tree; undo, redo and a script run; a restored copy keeps the history before its base, with and without a gap); `web/unit/autosave.test.mjs` (a new base keeps the whole journal and the restored history equals the original); `e2e/history.spec.ts` (an element's history and Restore, a view's history with a deleted figure and the view as it was, the history after a reload and Save History…); 113 UI tests |
| 24c | Bug: Restore of an older change overwrote later changes without a word; no mark on the restored change (rules accepted 2026-12-22, table above). The history now tells each field change how many later transactions changed the same field of the same object (`FieldChange::later`): **Restore** on the newest change runs at once, on an older one an in-app dialog asks first and lists the later changes it overwrites ("This overwrites 11 later changes to Name", with version, author, time and value). A restore is a command of its own, `{ "type": "restore", "reverts": N, "command": {…} }` (`Command::Restore`, which the history offers as `FieldChange::restore`; a restore inside a restore and a version not in the past are refused with `invalid-restore`): it goes through the normal `dispatch` and so also through the collaboration protocol, runs the inner command labelled "Restore Name" (…) and records the version it sets back in the new optional log field `restores` (within `beamFormat` 1). The reverted change shows a link "restored in version N" (`FieldChange::restored_in`), the restore "restores version N" (`HistoryEntry::restores`); a link selects the other entry and clears a filter that hides it. One field of a change that touched several objects (each op's subject counted: Arrange, a move of several figures, a feature on several, a script run or import that changed several, a paste) gets a disabled Restore with the reason (`FieldChange::whole_change_only`, the whole change is 24d); "created" is never reverted | `tests/history.rs` and `tests/commands.rs` (the newest change restored with the mark and label, the same ops as the plain command, the mark kept after an undo; the command from JSON, nested restores refused; an older change counts 11 later changes to Name and not other fields or objects; Arrange, a feature on two figures and a script run that renamed two elements are not restored alone, a script run that renamed one is; created never; a version not in the past refused; the mark in the exported log, kept by a restored working copy and a replay, a log without the field or with an unknown one replays the same); `web/unit/session.test.mjs` (restore through the session); `e2e/history.spec.ts` (the newest change without a question and its mark, an older one asks with the list, Cancel changes nothing, the links select each other also through a filter, a move of two figures offers no Restore, created none) |

| 59 | Compare two states (2026-12-24): the open model with a file (`.archimate` as XML or ZIP, Open Exchange) or with an earlier state of itself. **Core** (`crates/archimate-core/src/compare.rs`): `compare(before, after, anyway)` gives a `Comparison` (types generated for the UI) with one `ObjectChange` per object that is added, removed, changed or moved, its state on both sides, and each field before and after, references with their ids; an aspect per field (meaning, layout, order); kept XML as text; counts per kind; the folders and views the changes are in. It reads both models side by side in linear time, reports something exactly when the diff (49) is not empty, and swapped sides mirror it. Matching is by id, in one function (`before_id_of`) that 61 can replace. Two models with less than a tenth in common are only counted. `Editor::first_version` and `saved_version` say which earlier states the log still has. **UI**: the tab **Compare** (`web/src/compare-panel.ts`, `compare-rows.ts`): **Compare with File…** (also in Import ▾ and the context menus), **Since Opened**, **Since Last Save**, and **Compare with Now** on each entry of the History tab; Before and Now with **Swap**; counts, filter by kind of change, object and name, **Hide layout changes**; a tree by folder and view with signs; the fields of the selected object, long texts line by line; Export CSV. **Views Side by Side** (`compare-views.ts`) is a tab of the editor area: each side drawn from its own model, differences framed and signed, scrolling and zooming together, read-only. After a change the comparison is marked, with **Compare Again**. Releases (56) and branches (57) only need to hand over a model. Left: 59b, 59c | `tests/compare.rs` (75 random sessions on three models, each compared after every step and from the start: agrees with the diff, mirrors when swapped, every place it names is there; files edited by real Archi: `properties-edits`, `structure`; layout, order, kept XML, type change, whole views, ids twice, two other models, earlier states); `web/unit/compare-rows.test.mjs`; `e2e/compare.spec.ts` (13 tests: file, history, swap, filter, side by side, images of a ZIP file, out of date, two models, broken and hostile files, export, keyboard, 5,000 changes, a viewer, narrow, German); `examples/scale.rs`, `web/bench/wasm.mjs` (PERF-9) |
| 56 | Releases (baselines), kept in the browser (2026-12-24). A release is the `.archimate` file of the moment, byte for byte as Save writes it with its images, and a record (`beamFormat` 1): name, version, time, file and model name, counts, status, notes. Name, version, time and content never change; the status (draft, approved, retired) and the notes can, and **every status stays listed with its date**. Releases belong to the **model's id**, so they are there after a reload, in another working copy and when the file is opened again. **Storage**: `releases.ts` (rules, no DOM), `releases-browser.ts` (IndexedDB database `beam-releases`, record and file in one transaction). **UI**: the tab **Releases** (`releases-panel.ts`), also **New Release…** in the context menus: list, **Open to Look At** (`release-viewer.ts`: views, search, the clicked object, read-only), **Compare with Now** (59), **Export…**, **Restore** (one undo step, `Editor::restore_state`; the History tab names it), **Status and Notes…**, **Delete…** after a question. A full or blocked storage is said, what was typed is offered again and the state can be saved as a file. In a shared model: no new release and no restore, with the reason. Left: 56b, 56c, 158 | `tests/releases.rs` (one step, undo and redo, images that changed or are gone, the log runs again after a reload, another model and damaged ids refused); `web/unit/releases.test.mjs` (what changes and what does not, taken names, full and blocked storage, another tab, newer format, file names); `e2e/releases.spec.ts` (the whole flow with reload and reopening, images, storage full and blocked, deleted in another tab, hostile names, a shared model, German, 400 px, keys); real Archi 5.10 opens a release with images and prints the same as for the file it was made from (`tests/probe-release-check.ajs`); `bench/browser.spec.ts` |

The basis: invertible ops (every op knows its before value), transactions, lossless XML (snapshots
are real `.archimate` files).
