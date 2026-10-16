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

### 24 · Change history per object · F · P2 · [ ]
- Who changed what and when, before and after, for every element, relationship, view and folder.
  "History" in the inspector (field-level before/after, author, time), "show the view as it was",
  restore a value. Requested 2026-10-14; design in `docs/collaboration-concept.md` §9.
- Built as an index over the transaction log (47): each op names the objects it touches and holds
  the value before (ops are invertible). Before a server exists, the log is kept with the model in
  the browser (52) and can be saved next to the `.archimate` file as JSON with `beamFormat`.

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

Nothing yet. The basis exists: invertible ops (every op knows its before value), transactions,
lossless XML (snapshots are real `.archimate` files).
