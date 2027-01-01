# Handoff: where Beam stands and how to continue

Last updated 2027-01-01. Start a new session by reading this file, then
`CLAUDE.md`, `docs/BACKLOG.md` (epics and stories, "Next up") and `docs/DECISIONS.md`.

## Now: the new interface (story 201), waiting for the user's choice

State on 2027-01-01. 0.5.0 is the latest release; 0.6.0 is the user interface (epic E13).

**Story 201 is under way, and nothing of the new interface is built in Beam.** The user wants designs first ("noch nichts umsetzen"). It is
all in pull request [#131](https://github.com/mapmyenterprise/beam-ea/pull/131) (branch `ui-concept-analysis`, documents and a click dummy
only), open: merging it needs the user's yes.

- `docs/design/ui-analysis.md`: personas, 45 use cases, today's interface measured, 17 findings, requirements, steps of the migration.
- `docs/design/prototype/index.html`: three designs (A, B, C) to click through, one file, throwaway code. The same page is a private artifact
  of the user, https://claude.ai/artifact/9kPCCYF6qHggCcJumywsgb; only the user can share it. A change to the file needs a new version there.
- `docs/design/designs.md`: the designs compared, and the plan for the user tests.
- What the user has decided is in `docs/DECISIONS.md` ("the new interface: who it is for"). The design itself is **not chosen**.
  Measured, the three give the view about the same room (50 to 53 %, today 34 %), so the tests are to decide.

**Next, in this order:**
1. The user clicks through the dummy and says what is wrong or missing; change the dummy accordingly.
2. User tests, 3 to 5 people, two designs each. Open: who takes part, and whether the personas and their numbers are right.
3. The choice goes into `docs/DECISIONS.md`; then 202–205, 212, 223, 85 and 163 are rewritten to fit it. Left in 201: the dialogs one by one,
   in both languages.

**Work that does not depend on the choice:** bug 222 (a context menu higher than the window). The check of saving (63) by hand in Chrome and
Edge is still open, a person has to do it. Not checked: what a real server does when a viewer deletes a figure (seen with a mock only, in 223).

**Merged since 0.5.0, not released:** the name Beam EA and the repository `beam-ea` (#127, #128), the view over the tabs of the panel (219,
#129), rules that keep room for a graph database and several models (220, 221, #130: design only, not to be built yet).

**Two machines:** the Linux machine has the whole toolchain and works on 201; the Windows machine leaves 201 alone.

## 0.5.0 is released

`v0.5.0` (2026-12-25): save into the opened file (63), merge in the browser (177, step 1), and the server for production: backup (72),
observability and audit (74, 170), hardening (75), privacy (76), REST API (65), `/mcp` (66). Release check: Archi 5.10.0 reads the
release models as the originals; the browser benchmark, run in turns with 0.4.1 on one machine, shows no regression, but opening the
large model is at 3 to 4 seconds there (budget 3; the CPU was throttled). Still open: the check of 63 by hand in Chrome and Edge.

`v0.4.1` (2026-12-25) is a security release, built on `v0.4.0` and merged into `main` afterwards: jArchi scripts run in a
sandbox, sign-ins are limited (both from 75), connections in a circle are in the file (178). Advisories: GHSA-pqjr-rq62-fg8f and
GHSA-hhrv-qgmw-3gxj.

`v0.4.0` (2026-12-24): queries, compare, imports with a review, releases of a model, the program `beam` with MCP, large models.
With it come ready-made programs (`programs.yml`, story 160). What came before:

Goal of the user: **an MVP that works like Archi, plus live collaboration**. Released 2026-12-23 as `v0.3.0`;
real Archi opened the release models and the export of a three-user session on the Docker image without
errors (story 141). `v0.3.1` (same day) fixes the header in narrow windows (150) and the server guide.
`v0.3.2` (2026-12-24) is a security release: a crafted colour in a file could run code in the page. It was
built on `v0.3.1` and merged into `main` afterwards. Text from a model that goes into markup must be
checked or escaped (`colour()` in `view.rs`, `web/e2e/hostile-file.spec.ts`).

- **Done since:** what a user coming from Archi notices first: 150, 104, 105, 107 and 108. They shipped with 0.4.0.
- **Large models (54):** within the budgets; left is the first selection after opening (about 50 ms).
- **Shared models:** undo of property changes (143), imports, merges and scripts (144: the command `applyPatch`,
  `docs/architecture/collaboration-client.md` "Patches"). The server's `max_message_bytes` is 8 MB now.
- **Graph index (84):** `Indexed` in `index.rs` answers what a query needs (concepts by type, neighbours, views, folders),
  in model order. New code that asks such questions uses it instead of walking the model.
- **Graph queries (23):** the language in the core (`graph_query/`, reference `docs/query-language.md`), the Query tab
  (`web/src/query-panel.ts`), `beam.query` in scripts. Ideas for more: 23b.
- **Compare (59):** `compare.rs` in the core, the Compare tab (`web/src/compare-panel.ts`) and the views side by side
  (`compare-views.ts`). Left for later: the HTML report (59b) and models on the server (59c).
- **Import with a review (61):** the core plans and applies (`import_review.rs`, `importer.rs`), the dialog is
  `web/src/import-review.ts` with the decisions in `import-decisions.ts` and the list it shares with Compare
  (`change-list.ts`). "Changed on both sides" waits for the three-way merge (60).
- **Releases (56):** the Releases tab (`web/src/releases-panel.ts`, rules in `releases.ts`, viewer in `release-viewer.ts`),
  kept in the browser by the model's id. Left for later: on the server (56b), limited to folders (56c), all in one file (158).
- **Damaged files (159):** ids that are there twice or missing are repaired where a model is read or an editor is made
  (`ids.rs`), and listed to the user (`web/src/repaired-ids.ts`). Lost ids that references still name: 166.
- **Command line and MCP (67, 66 step 1):** the program `beam` in `crates/beam-cli` (`docs/cli.md`, `docs/mcp.md`). Files are
  written whole or not at all (`files.rs`); a language model proposes, `commit_changes` saves (`mcp/changes.rs`). The same tools on a
  server's shared models are `/mcp` (66 step 2, `v1/mcp.rs`; shared tools in `crates/beam-mcp`), tried with Claude Code 2.1.355. Left: OAuth (217),
  signed programs (81), pictures of views (161).
- **SQL (28):** the second language of the Query tab, SQLite in a worker (`web/src/sql/`), loaded with the first query; the
  tables come packed from `tables.rs`. `npm run build` checks the download sizes (`web/tools/size-check.mjs`). Ideas: 164.
- **Script runs (50):** the worker sends back only what the script changed, as a patch (`Editor::changes`), and the page makes it
  as one step on the model as it is (`Editor::apply_changes`).
- **Backup and restore (72):** `crates/beam-server/src/backup.rs`, a backup every night and by command, tried in CI's Docker job. A tab that was ahead of the restored state notices by the
  mark of its version (171, `Applied::mark` in `sync.rs`).
- **REST API (65, steps 1 and 2):** `/api/v1` for reading and writing, `crates/beam-server/src/v1.rs` with `openapi.json`, guide `docs/api.md`; access tokens work
  only there, the session cookie only elsewhere. Paging and search shared with MCP: `listing.rs` in the core. A change runs on a copy (`batch.rs` in
  the core, shared with MCP) and goes to the model's actor as one `applyPatch`. Events (step 3): `v1/events.rs`; a stream knows only its
  place in the history and reads the store, so it needs no loaded model. A `position` is a version with a mark (restored backups).
- **Three-way merge (60, step 1):** the engine is `merge3.rs` in the core, used by `beam merge3`, also as Git's merge driver (`docs/cli.md`).
  In the browser (177, step 1): `web/src/merge-review.ts`, merged in a worker (`merge-worker.ts`), applied as one patch. Next: preview of the
  views, the base from the history.
- **Save into the opened file (63):** `model-file.ts` (compare with the disk, write), `save-model.ts` (what the user is asked). The browser's own
  permission question cannot be tested by a program: the list for a person is in the story.
- **Hint line (193):** `#hint` lies over the lower edge of the view and stays until the user's next action.
- **Watching the server (74, 170):** `metrics.rs` (Prometheus, on an address of its own, off by default), `audit.rs` (who did what; written
  in the same transaction as the change), `status.rs` and `web/src/collab/health.ts` (administrators are warned when backups fall behind).
- **Connections in a circle (178):** refused on the result of every change (`edit/circles.rs`); the order of a figure's connections
  comes from `nesting.rs` alone. Left: 188, 189, both careful with stored logs.
- **Security hardening (75):** the threat model is `docs/architecture/threat-model.md`. The Content Security Policy is in `web/index.html`
  and, the same, in `web.rs`; scripts run in `script-sandbox.html` (`web/src/jarchi/sandbox.ts`); a model's size is checked in `hub.rs`
  for people and programs. UI specs import `test` from `e2e/test.ts`, which fails on a violation. Left: 184, 185, 186.
- **Privacy (76):** `docs/operations/privacy.md` says what is stored where and how long. The export of a user's data is `privacy.rs`; a
  restore deletes accounts again that were deleted since the backup (`backup.rs`). New places that store something about a person
  belong in the guide and in the export. Left: deleting a shared model (194).
- **When there is room:** 149, the old error-log entries.
- **Repository:** `mapmyenterprise/beam-ea` (until 2026-12-31 `beam`) is public since 2026-12-22, with a rewritten history (one author
  address). The old repository is private; never push commits from an old clone here. Issues #1-#61
  kept their numbers, old pull requests are closed issues labelled `archived-pr`.
- **Defaults taken, the user may change them:** administrators own every model; sessions in memory; invite
  links are for one person unless the owner says otherwise; the pointer is shared unless switched off;
  Find/Replace on Ctrl+H.
- **Working rules:** at most three lanes at a time on this machine, each with its own worktree and port, agents at effort medium, Sonnet for simple work; CI skips the Web
  job on drafts; merge when CI is green, with merge commits. Every new command goes into
  `crates/archimate-core/tests/common/mod.rs` `step`, so the random collaboration test covers it. Building
  the server on Windows needs WinLibs GCC on PATH. Keep the Archi window closed during oracle runs.

## State of the repository

- **`main`** holds everything: the old work branch `workbench-inspector-palette-search` was merged
  with the 0.2.0 release (PR #1, merge commit `acaf8a4`, 2026-10-20). New work starts on a branch
  from `main` and comes back by pull request. GitHub repo **`mapmyenterprise/beam-ea`** (moved from
  `smartRes1/beam` on 2026-10-20) is public since 2026-12-22.
- **Released: Beam 0.2.0** (2026-10-20), tag `v0.2.0` on `acaf8a4`, GitHub Release with
  `beam-web-0.2.0.zip` + `.sha256` published by `.github/workflows/release.yml`.
- Tag **`v0.1.0`** on `543bbd6` (R1), pushed 2026-10-19; no GitHub Release for it.
- All checks green at the last commit (the commands are in CLAUDE.md): `cargo test` (32 suites, all
  oracle tests), clippy and rustfmt, `npm run typecheck / lint / format:check / test:unit / test:e2e`
  (105 Playwright tests), the benchmarks (`cargo run --release --example scale`, `npm run bench`).
  CI (`.github/workflows/ci.yml`) green on GitHub since 2026-10-19 (run 39284937994).
- Line endings: `* text=auto eol=lf` in `.gitattributes`, so every checkout is LF (Prettier needs it);
  the Archi fixtures keep their bytes through their `-text` rules.

## What Beam can do now (all checked against real Archi where Archi has the feature)

The "All stories" index in `docs/BACKLOG.md` shows what is done. In short:

- **Workbench**: model tree with search/filter (left), palette with Archi icons + Note/Group
  (right), inspector / Scripts / Hints tabs (bottom), resizable panels, context menu everywhere.
- **Editing**: create/move/resize/nest (ARM), connect, reconnect ends (propagates to other views
  like Archi), bendpoints, copy/cut/paste (Archi's CopySnapshot rules), notes, groups, plain
  connections, folders and views from the tree ("New ▸"), drag to move in the tree, delete
  view/folder, properties, documentation, appearance, specialization images, undo/redo.
- **Files**: `.archimate` plain XML and Archi's ZIP archive with images; CSV export/import
  (byte-identical) plus a configurable table export (CSV, ZIP, folder, Excel; export profiles in
  Settings), Open Exchange export/import (byte-identical), model merge (Archi's Model
  Importer), view export PNG/JPEG/SVG/PDF.
- **jArchi scripts** run in the browser (Web Worker), same output and model as real Archi for
  the oracle scripts in `tests/jarchi-oracle/`.
- **Editor tabs**: several views and the Visualiser as tabs, close, reorder, split into two panes
  (`web/src/editor-tabs.ts`); model tree Expand / Collapse.
- **Visualiser** (tab next to the open view): graph around the selection with any depth or the whole
  model, filters, three layouts, drill down, hide/pin, presets, Generate View.

## Session 2026-10-16: architecture review, backlog as epics and stories

The user asked to consolidate the state, review the architecture against the coming goals (graph
queries, API, MCP for language models, live collaboration, releases / branches / versioning per
folder, import with conflict detection, compatibility with the formats), research technologies,
and write functional and non-functional requirements (operations, security, backup) into the
backlog as epics and stories. **Not to implement them.** Results:

- `docs/architecture/review-2026-10-16.md`: state, findings, target architecture (one write path:
  command → ops → transaction), technology proposals, roadmap (phases A–D), decisions D1–D8 for the
  user. Behind it: `review-2026-10-16-web.md` (web UI review with `file:line` evidence) and two
  research reports with sources (`research-2026-10-16-*.md`).
- `docs/BACKLOG.md` + `docs/backlog/E01…E13`: 13 epics; old items 1–43 kept their numbers; new
  stories 44–90. `docs/requirements/non-functional.md`: testable quality requirements with status.
- `docs/DECISIONS.md`: the backlog organisation and D1–D8 (accepted by the user the same day).
- Found: **bug 44** (a script run that changes a model drops its archive images; Save then writes
  the file without them) and **G2** (no index: 25,000 relationships took 500 s to create; `Rules::new`
  rebuilds a full index per command). Both are first in "Next up".
- Proposed next: phase A (foundation): 44, 45 + 80, 77 + 78, 46, 47, 48, 49, 51 (decision D1).

Later the same day the user accepted all eight recommendations ("wir folgen der Empfehlung") and
asked to fix 44 and 45, then to turn the review into a web page:

- **D1–D8 decided** (`docs/DECISIONS.md`, section 2026-10-16). D4 still starts with a short design
  session on the user's real use case before story 58.
- **44 fixed** (commit `23b4ee6`): `Editor::replace_with` keeps the current images; the UI rebuilds its
  image cache when the set of image paths changes.
- **45 done** (commit `ab4f712`): `crates/archimate-core/src/index.rs`, the id index the editor keeps
  beside its model and every op updates (`apply` in `edit.rs` now navigates only through it).
  `Rules` reads concept types and relationship ends from it (`Rules::indexed`, `editor.rules()`;
  `Rules::new(model)` builds a throwaway index). Folder entries are boxed (`Item::Element(Box<…>)`).
  `tests/index.rs` compares the index with a fresh one after 5,400 random commands. Large model:
  50k + 50k created in 0.33 s, a delete with cascade 0.17 ms. Still walking the model: the
  inspector (`query::inspect`), search, analysis, Visualiser (stories 54, 84).
- **80 started**: `crates/archimate-core/examples/scale.rs`; open: browser benchmark, CI check.
- **Web page** of the review for the user (German): https://claude.ai/artifact/6uvrLrHnnwS7aCC9fo9pJu
  (private; built from the files above, not part of the repository).
- Then the user said "ok Phase A - commite immer" (work through phase A, commit every step) and asked
  to plan releases and release notes. Done the same day, one commit per step:
  - **78** lint: clippy `-D warnings`, rustfmt (`rustfmt.toml`), ESLint with type information,
    Prettier for TypeScript; **77** CI workflow (not run yet: needs a push).
  - **80** benchmarks for Rust, WASM and the browser; the browser run found **bug 91** (the model tree
    laid the page out once per row: 4 s per edit at 5,000 elements), fixed. Large models in the
    browser are still slow (rename 5.6 s at 50k): story 54, diagnosed in its text.
  - **46** commands as data (`edit/command.rs`, `Editor::execute`, UI `dispatch`), **47** transaction
    log (`edit/log.rs`), **48** `ModelSession` change funnel (`web/src/session.ts`), **49** model diff
    and patch (`edit/diff.rs`; imports, merges and script runs commit their difference), **51** typed
    boundary (`web/src/generated/` from `ts-rs`), typed refusals, panic hook.
  - **92** release plan (`docs/RELEASES.md`) and draft notes for 0.2.0 (`docs/releases/0.2.0.md`);
    decisions R1–R3 wait for the user.
- Next: cut 0.2.0 once R1–R3 are decided and the branch is pushed (first CI run), with the checklist in
  `docs/RELEASES.md`; then phase B (52 autosave first) or story 54 (large models in the browser), as
  the user prefers.

## Session 2026-10-19: release decisions, first push

- The user accepted **R1–R3** as recommended (`docs/DECISIONS.md`, section 2026-10-19): `v0.1.0`
  tagged on `543bbd6`, a MINOR release per roadmap phase, GitHub Releases with the web app as a ZIP.
- Branch and tag pushed. The first CI run failed Prettier on CRLF files of the Windows checkout; fixed
  with an LF rule in `.gitattributes` (error log 2026-10-19). The second run is green (story 77).
- Next: cut **0.2.0** with the checklist in `docs/RELEASES.md` (the release
  workflow of story 92 first, or by hand); then phase B (52 autosave first) or story 54 (large models
  in the browser), as the user prefers.
- The user chose the release workflow first. Done the same day (story 92): `release.yml` (a `v*` tag
  runs the full CI, then publishes the tested `web/dist` as `beam-web-X.Y.Z.zip`), relative asset
  URLs (`base: "./"`), a notes check in `tests/version.rs`, the repeatable Archi check of the release
  build (`web/tools/release-models.mjs`, `tests/probe-release-check.ajs`: Archi 5.10 opens both saved
  models without errors and reads the same contents plus the added Goal), version 0.2.0, the
  changelog section and the final notes.

## Session 2026-10-20: Beam 0.2.0 released

- The user tested the packed release build (unzipped, served by `python -m http.server` from a
  subfolder), then said to merge: PR #1 merged into `main` (`acaf8a4`, same tree as the tested
  `6f90538`), tag `v0.2.0` pushed, release run 39399092829 green (CI, then Publish), the GitHub
  Release https://github.com/mapmyenterprise/beam/releases/tag/v0.2.0 checked: notes as in
  `docs/releases/0.2.0.md`, the downloaded ZIP matches its `.sha256`, holds one folder
  `beam-web-0.2.0/` (index.html, assets, both licences) and, served from a subfolder, opens the sample
  model in headless Chromium without errors and without requests outside the folder.
- The changelog and the notes say 2026-10-19 (the day the version was cut); the release was
  published 2026-10-20. Left as it is: the tagged files cannot change.
- Windows tip: Git Bash's `tar` does not read ZIP files; `C:\Windows\System32\tar.exe` does.
- Docs point to the next release: `docs/RELEASES.md` (0.3.0 next), `docs/BACKLOG.md` (Next up,
  Waiting), story 92 done (PR #2).
- **Repository moved** to the organisation `mapmyenterprise` (`docs/DECISIONS.md`, 2026-10-20): the
  org's placeholder repo `beam` renamed to `beam-placeholder`, then `smartRes1/beam` transferred with
  `gh api repos/smartRes1/beam/transfer -f new_owner=mapmyenterprise`. Releases, tags, PRs and Actions
  history came along; the old URLs redirect. Links in the repository and the 0.2.0 release text now
  name `mapmyenterprise/beam`; the placeholder's logo is `docs/images/logo.png` in the README.
  A CI run that was in progress during the transfer was cancelled by it (annotation "repository
  transferred", the push of the PR #2 merge): rerun such a run, there is nothing to fix.
- Next: **phase B, release 0.3.0**. 52 autosave is done (2026-10-24); the user lets Claude choose
  the next fitting story. Release notes for 0.3.0 start in `docs/releases/0.3.0.md`
  with its first user-visible change. Open from phase A: branch protection for `main` (story 77).

## Session 2026-10-24: Linux machine, autosave (story 52)

- Work now also happens on a **Linux** machine (Arch): Rust via rustup, Archi 5.10.0 in
  `~/.local/opt/Archi`, jArchi 1.12.0 in `~/.archi/dropins`, `sources/` cloned. `tools/run-jarchi.sh`
  and `tools/clone-sources.sh` are the Linux runners; Archi on Linux saves `.archimate` with LF
  (fixtures are CRLF). PR #4 (branch `linux-dev-setup`) holds that setup; not merged yet when this
  was written.
- **52 done** (branch `autosave`, decision 2026-10-24): every opened model is a working copy in
  IndexedDB (base + journal of logged transactions), restored exactly by `Editor::restore`
  (`crates/archimate-core/src/edit/log.rs`); `web/src/autosave.ts` (DOM-free, unit-tested) and
  `autosave-browser.ts` (IndexedDB, Web Locks). A reload reopens the tab's copy silently; a new tab
  offers unsaved copies; Recent ▾ in the header. REL-2, REL-3, REL-5, REL-6 met.
- Behaviour change for tests: **a reload no longer starts empty**; a test that reloads gets the
  model back (`canvas.spec.ts`, `table-export.spec.ts` adjusted). Each Playwright test has its own
  browser context, so IndexedDB starts empty per test.
- Autosave tests also run in Firefox and WebKit with `BEAM_ALL_ENGINES=1` (CI sets it and installs
  the browsers with `--with-deps`). WebKit does not start on Arch (missing Ubuntu libraries
  `libicu74`, `libxml2`, `libflite1`): it is checked in CI only. Firefox passes locally.
- The user said to pick the next fitting story without asking ("mit nächstem das am besten passt
  anfangen", 2026-10-24).
- **24 done** (branch `change-history`, based on `autosave`; decision 2026-10-24): the History tab,
  computed from the log (`crates/archimate-core/src/edit/history.rs`, `web/src/history.ts`). The
  autosave journal now keeps every transaction (the entries before a base are the history). Open
  follow-up: 24b (history across reopening a file, loading a saved history). When PR #5 is merged,
  rebase `change-history` onto `main`.
- After the user's test (2026-10-24, commit `d5d975a` on `change-history`): the History tab now has
  the bottom panel's height (it grew with its content and could not be resized), scrolls under a
  sticky head, and filters by kind of change, undo steps and text. Fixed on the way: the bottom
  splitter measured the hidden Properties panel when another tab was shown.
- **Open question from the user: restoring.** Restoring single values can override later changes
  and break combined changes; the user wants it consistent, with a restore as a new change and a mark
  on the old one, and asked about retention, deleting, switching off and a central log. Analysis and
  proposed rules: E09 ("Restoring from the history: rules"), proposal in `docs/DECISIONS.md`
  ("Proposed"), stories **24c** (bug, P1), 24d (rollback), 24e (whole log view), 24f (retention),
  24g (bring back deleted). **The user accepted the rules as proposed on 2026-12-22** (`docs/DECISIONS.md`);
  24c is next.
- Serde-wasm-bindgen sends `None` as `undefined` while ts-rs types say `null`: compare with
  `== null` in the UI.

## Session 2026-10-14 (evening): working autonomously

The user said: do 16, then 17, then the further items, and will review everything the next day.
Log of what was done in this run (newest last):

1. **Viewpoints (15)** done: inspector select, ghosting (matches Archi's render
   `tests/fixtures/expected/viewpoint-main-view.png`), palette filter, grey model tree. jArchi
   `view.viewpoint` followed later (oracle `viewpoint.ajs`, item 6 below).
2. **Zoom, pan, grid, snap (16)** done. GEF Classic/Draw2d is now a reference source
   (`sources/gef`, tag `R_3_29`); facts in `knowledge/archi-internals/canvas.md`. Snapping (grid +
   alignment guides) is ported from GEF into `crates/archimate-core/src/snap.rs` and **on by default
   like Archi**; Alt drags freely. Tests that check exact drag positions switch it off in
   `beforeEach` (see `editing.spec.ts`).
3. **Layout tools (17)** done: `edit/layout.rs` (align and match to the primary selection, distribute,
   default size per figure type, z-order, all from the GEF/Archi source),
   `Arrange ▾` menu + canvas context menu + draw.io shortcuts, GEF click-selection rules (Shift =
   append/primary, Ctrl = toggle, a press on a selected figure decides on release), marquee
   selection, eight resize handles, arrow-key nudging. New backlog: 39 (Archi Canvas views: the only
   lockable objects; ArchiMate figures have no lock), 40 (equal-spacing
   hints, distance labels).
4. **Equal spacing (40)** done (beyond Archi): row/column gap matching and centring with measured
   markers, "Snap to Equal Spacing" in the Grid menu. Correction on the way: ArchiMate figures are
   never lockable in Archi (only Canvas-plugin objects), so the layout code has no lock check;
   backlog 39 is now "Canvas views".
5. **Versioning (34)** done: `CHANGELOG.md` with 0.1.0 = everything up to here, one version in
   `Cargo.toml` + `web/package.json` (checked by `tests/version.rs`), header + "About Beam",
   format-version rule (`beamFormat`) in `docs/DECISIONS.md`. **Not done on purpose:** the git tag
   `v0.1.0` (a release is the user's call). From now on, changes go under `[Unreleased]`.
6. **jArchi `view.viewpoint`** done: getter/setter/`attr` and `isAllowedConceptForViewpoint` in
   `web/src/jarchi/runtime.ts`; oracle `tests/jarchi-oracle/viewpoint.ajs` run in real Archi by the
   jarchi-specialist (`tests/fixtures/jarchi/viewpoint.*`), Beam matches (`scripts.spec.ts`).
7. **Analysis tab (27, first part)**: Archi's Navigator + depth analysis (`analysis.rs`,
   `web/src/analysis.ts`, knowledge `archi-internals/analysis.md`). The generated/editable query
   waits for the language choice (23, **user decision**).
8. **Templates (35, Archi part)**: `.architemplate` read/write, New Model from Template, Save As
   Template with Archi-style thumbnails (`template.rs`, knowledge `templates.md`). The CI/colour-scheme
   part needs a design decision with the user (how the scheme is stored and applied).
9. **Connections to connections (38) + Archi's OrthogonalAnchor**: the jarchi-specialist built
   `conn-to-conn.archimate` with Archi's own computed geometry; `anchors.rs` ports OrthogonalAnchor,
   EllipseAnchor (Junction), LineConnectionAnchor and the connection-figure bounds. **Important
   finding:** Archi's default `orthogonalAnchor` preference means lines run straight through the
   overlap of two figures, not centre to centre as Beam drew them before. A broader anchor oracle
   (`tests/build-fixture-anchors.ajs`, many shapes and positions) followed, see 10.
10. **Anchor oracle** (92 cases, `anchors.archimate` + `anchors-geometry.txt`, built by the
    jarchi-specialist): Beam matches Archi's points in all 92 after adding Draw2d's FanRouter
    (several straight connections between the same two figures get an offset middle point that is
    not stored in the file; the UI only offers "new bendpoint" there).
11. **Validator (20)**: Archi's eight checkers ported (`validator.rs`; explanations HTML-escape model
    text), Validator tab and "Validate Model". An oracle run of Archi's own Validator (reflection on
    the hammer plugin) by the jarchi-specialist: Beam's output is identical for both fixtures
    (`tests/validator.rs` `matches_archis_validator`).
12. **Label expressions (31)**: `labels.rs` (all ten Archi renderers, prefixes, recursion limit,
    escapes), rendering on figures/connections/tree, `nameVisible`, inspector field, jArchi
    `labelExpression`/`labelValue`. Oracle: real Archi renders 153 expressions + 8 tree labels
    (`build-fixture-labels.ajs`); Beam matches all 161 (`labels_oracle`). Markdown → text is a port of
    Archi's `MarkdownConverter.toText` in `markdown.rs` (pulldown-cmark).
13. **UI languages (29)**: `web/src/i18n.ts` (`t("English text", {param})`), `web/src/i18n/de.json`
    complete, language picker in the header, `web/tools/i18n-check.mjs` (missing keys, `--unwrapped`
    literals), `e2e/i18n.spec.ts`. New UI text: wrap it in `t()` and add the German line, or the test
    fails. ArchiMate terms stay English (DECISIONS).
14. **Relationships to/from relationships (38)**: create and reconnect on the canvas, either end on a
    connection. Archi nests connections that start on connections; Beam keeps them flat in the owning
    figure's list (`io.rs`, `connection_owner` in `edit.rs`). Oracle `conn-from-conn.archimate`; all
    edits reproduce Archi's XML. Copy/paste of such connections is still skipped.
15. **Table export (41, 2026-10-15, asked for by the user)**: `tables.rs` is the relational view of
    the model (Archi's three tables + views, view_objects, view_connections, folders, extra columns);
    `csv::export_csv` now runs on it and is still byte-identical to Archi. `xlsx.rs` writes Excel
    without a library (checked with openpyxl). UI: `web/src/table-export.ts` (export dialog: profile,
    scope = whole model / tree item / current view / selection on the view, ZIP / separate files /
    folder via `showDirectoryPicker`), `web/src/settings.ts` (Settings dialog: General, Canvas,
    Export profile editor; profile files with `beamFormat` 1). Tree context menu "Export to CSV/Excel…".
    SQL (28) can build on `tables.rs`.
16. **Visualiser (42, 2026-10-15, asked for by the user)**: Archi's Visualiser read from the source
    (`knowledge/archi-internals/visualiser.md`), built beyond it with the user's choices: a tab in the
    canvas area (`#canvas-tabs`: the open view | Visualiser), around the selection (follows it unless
    pinned) or the whole model, any depth, viewpoint/type/text/property/specialization filters, force /
    layered / radial layouts, Go Into / Back / Home, hide and pin nodes, presets (Settings ▸ Visualiser,
    preset files `beamFormat` 1), export image, Generate View (one undo step; Archi loads the result with
    the same bounds, probe `tests/probe-generated-view.ajs`). Core `visualiser.rs` (graph + deterministic
    layouts, drawn as a `Diagram` outside the model), UI `web/src/visualiser.ts`. After the user froze
    the browser with a big whole-model graph: grid-based layouts on a work budget and a size limit
    (default 1,000 elements / 3,000 relationships) with Draw Anyway / Change Limits / Reset Visualiser.

## Order of work

"Next up" in `docs/BACKLOG.md` (roadmap in the review, §7). The earlier order (Analysis area 27 + 23 +
28, then the Property Workbench 14b, then collaboration P0 and history) is kept inside the roadmap:
P0 is now story 46 in phase A, the Analysis area and history are phase B.

## Waiting for the user

The list is in `docs/BACKLOG.md` ("Waiting for the user"): the D4 design session,
Property Workbench feedback (14b), colour schemes (35), EDGY licence (37), Sketch/Canvas views (39), plugins (36),
table export defaults. Decided 2026-12-22: the restore rules (24c–24g), public with 0.3.0 (30),
the Connect tool falls back to Select like Archi (82, now an open story).

## Working agreements (also in CLAUDE.md)

- **English** for UI, code, docs, commits, decisions (`docs/DECISIONS.md`). Older German parts in
  `knowledge/` are to be translated (backlog 30).
- **Oracle first**: for every feature Archi has, a `jarchi-specialist` agent builds a fixture with
  real Archi (`tests/build-fixture-*.ajs`, CLI providers in `tests/fixtures/exchange/README.md`),
  then a Rust test compares Beam's result. Only one Archi process at a time.
- After each step: tests green, look at the Playwright screenshots, update the backlog, commit.
- Every surprise goes into `knowledge/error-log.md` and the matching knowledge file.

## Tooling lessons from this session

- Python 3.14 is installed (since 2026-10-14, per-user via winget, with pip and the `py`
  launcher). Shells opened before the install still resolve `python` to the Microsoft Store
  stub; open a new terminal. Node still works for scripts.
- Editing files with `node -e` / heredoc template strings mangles `\x..`, `\\` and `` $` ``
  (JS replace patterns). For code with escapes or backticks, use the Edit tool.
- Files are checked out with CRLF; Archi fixtures must stay byte-identical, so fixture folders
  are `-text`/`binary` in `.gitattributes`. "LF will be replaced by CRLF" warnings are harmless.
- Python's text mode on Windows writes CRLF: edit files with `io.open(p, encoding='utf8', newline='')`.
- Playwright needs `npm run build` first (it serves `web/dist`); the test window is 1400×1100.
- Archi quirks that look like bugs but are Archi's own nondeterminism (compare as sets): merge
  connection order, ZIP image order, "first instance" of a concept in a view.

## Where things are

| What | Where |
|---|---|
| Backlog: rules, epics, next up, index of all stories | `docs/BACKLOG.md`, epics in `docs/backlog/` |
| Quality requirements (performance, security, backup, …) | `docs/requirements/non-functional.md` |
| Architecture review, target architecture, technology research | `docs/architecture/` |
| Decisions (decided and proposed) | `docs/DECISIONS.md` |
| Collaboration concept (decided parameters §8, history §9) | `docs/collaboration-concept.md` |
| How Archi works (formats, rules, rendering, importer, CSV, OEF, viewpoints) | `knowledge/archi-internals/` |
| jArchi API and how Beam implements it | `knowledge/jarchi-in-beam.md`, `knowledge/api-cheatsheet.md` |
| Oracle fixtures | `tests/fixtures/` (`exchange/`, `expected/`, `jarchi/`), list in `tests/MODELS.md` |
| Core | `crates/archimate-core/src` (`edit.rs` + `edit/*`, `io.rs`, `archive.rs`, `csv*.rs`, `oef.rs`, `importer.rs`, `view.rs`, `viewpoints.rs`, `query.rs`, `script.rs`) |
| UI | `web/src` (`main.ts`, `inspector.ts`, `palette.ts`, `menu.ts`, `exchange.ts`, `export-image.ts`, `jarchi/`, `hints/`) |
