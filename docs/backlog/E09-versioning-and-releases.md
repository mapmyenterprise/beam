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

### 24b · History across reopening a file; load a saved history · F · P3 · [ ]
- **Why:** the history (24) starts when a model is opened from a file; opening the same file again
  starts a new one, and a saved `<model>.history.json` cannot be read back yet.
- **Acceptance:** Open offers the history file next to the model (or the working copy of the same
  file) and shows its entries before the new ones, read-only; a history that does not belong to the
  model (other model id, or the model differs from the log's end state) is refused with a message.

### 56 · Releases (baselines) · F · P2 · [ ]
- **Why:** architecture boards approve a state of the model ("Target 2027, approved 2026-11-02");
  that state must stay retrievable while work goes on.
- **Acceptance:** create a release from the current state with name, version, status (draft,
  approved, retired), notes and optional scope (folders/views); a release is immutable; list,
  open read-only, compare with now (59), export as `.archimate` (Archi opens it), restore as a new
  commit. Before the server: releases stored with the local model (52); with the server: shared.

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

### 59 · Compare two states · F · P2 · [ ]
- Compare the model with a release, a branch, a file or another model: tree with added / removed /
  changed markers, field-level before/after, views side by side with changed figures highlighted
  (the split panes of 43). Built on the diff (49).

### 60 · Three-way merge engine and conflict review · NF · P2 · [ ]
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

## Done

| # | Story | Proof |
|---|---|---|
| 24 | Change history per object (decision 2026-10-24). Read from the transaction log, nothing stored twice: `Editor::object_history(id)` (`crates/archimate-core/src/edit/history.rs`) pairs each op with its inverse and reports, newest first, who, when, the kind (do, undo, redo, replace) and each field change with before and after: created, deleted, added to or removed from a folder, name, documentation, purpose, viewpoint, note text, properties per key, attributes, features, bounds, bendpoints, source and target, folder (also a move in the tree, which is a remove and insert), parent figure, specializations, images, version. A view lists the changes to its figures and connections, deleted ones included (found through the log's insert ops); unnamed objects show their type. Each change carries the command that restores the value before while the object holds another value. `Editor::model_at(seq)` applies the inverses to a copy ("show the view as it was", WASM `renderViewAt`). The autosave journal now keeps every transaction; `Editor::restore` keeps those before the base as history. UI: **History** tab beside Analysis, **Restore**, **Show View as It Was** (the changed figure selected), **Save History…** (`<model>.history.json`, the log export with `beamFormat` 1). Found on the way: a new base skipped the journal entries written since the last write (harmless while they were deleted) | `tests/history.rs` (fields with before and after, author, time and order; restore of a name and of one property among others, nothing to restore once equal or deleted; a view with a figure moved and deleted, its type and the view as it was, `model_at(0)` equals the opened file; a folder's added and removed items and a move in the tree; undo, redo and a script run; a restored copy keeps the history before its base, with and without a gap); `web/unit/autosave.test.mjs` (a new base keeps the whole journal and the restored history equals the original); `e2e/history.spec.ts` (an element's history and Restore, a view's history with a deleted figure and the view as it was, the history after a reload and Save History…); 113 UI tests |

The basis: invertible ops (every op knows its before value), transactions, lossless XML (snapshots
are real `.archimate` files).
