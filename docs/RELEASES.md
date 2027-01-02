# Releases

How Beam is released, what the next releases contain, and the checklist for cutting one. Written
2026-10-16 at the user's request ("Release und Release Notes planen"); the user accepted the three
decisions at the end (R1–R3) on 2026-10-19.

## What a release is

- A **version** in the one SemVer number of the project (`0.MINOR.PATCH`; `Cargo.toml` workspace and
  `web/package.json` agree, `crates/archimate-core/tests/version.rs` checks it): MINOR for features
  and for any change to a format Beam writes besides the Archi file, PATCH for fixes only
  (`docs/DECISIONS.md`, "Format versions" and story 34).
- A **git tag** `vX.Y.Z` on `main`.
- A **`CHANGELOG.md` section** `## [X.Y.Z] - date`, opening with one or two sentences on what the
  version is about (Keep a Changelog). Every user-visible change already adds its line under
  `[Unreleased]` in the commit that makes it, so the section exists before the release.
- **Release notes** for readers who do not read changelogs: highlights first, then compatibility,
  known limitations, and a pointer to the full changelog. Drafts live in `docs/releases/X.Y.Z.md`
  and grow while the release is being built; they become the GitHub Release text.
- **Artefacts:** the built web app (`web/dist`) as `beam-web-X.Y.Z.zip`, which runs from any static
  web server, and from 0.4.0 on the program `beam` for Linux, Windows and macOS (160). Later: the server container (73).

## Plan

| Version | Content | When | State |
|---|---|---|---|
| **0.1.0** | The first numbered version: Archi's files losslessly, editing with Archi's rules, canvas, workbench, jArchi scripts (`CHANGELOG.md`) | 2026-10-14, commit `543bbd6` | in the changelog; tagged `v0.1.0` on 2026-10-19 (R1); no GitHub Release |
| **0.2.0** | The `[0.2.0]` section of the changelog: Visualiser, editor tabs and split panes, Validator, label expressions, templates, Analysis tab, table export (CSV/Excel), connections on connections, German UI; big models fast; fixes (images kept after scripts, Archi's anchors). Under the hood the foundation of roadmap phase A: model index, commands as data, transaction log, change funnel, diff and patch, typed WASM boundary, CI, lint, benchmarks | cut 2026-10-19, published 2026-10-20; tag `v0.2.0` on `acaf8a4` (the merge into `main`) | **released:** GitHub Release with `beam-web-0.2.0.zip`; notes [`docs/releases/0.2.0.md`](releases/0.2.0.md) |
| **0.3.0** | **The MVP** (decided 2026-12-22): Beam works like Archi, plus live collaboration. Autosave and a local model library (52), history per object (24, 24c); collaboration 19.1–19.7 with the server (69, 70, 71 step 1, 73: one Docker container); Archi parity (90, 14, 82); open-source readiness (30): the repository becomes public with this release | 2026-12-23, tag `v0.3.0` | **released:** GitHub Release with `beam-web-0.3.0.zip`; notes [`docs/releases/0.3.0.md`](releases/0.3.0.md) |
| **0.3.1** | Fixes: header and view toolbar in narrow windows (150), the server guide's password file on Linux | 2026-12-23, tag `v0.3.1` | **released:** GitHub Release with `beam-web-0.3.1.zip`; notes [`docs/releases/0.3.1.md`](releases/0.3.1.md) |
| **0.3.2** | Security release: colours in a crafted file could run code in the page; crafted commands (154), files with endless nesting and huge archives refused; the CSV import's crash (153), characters Archi cannot read | 2026-12-24, tag `v0.3.2` on the release commit, built on `v0.3.1` because `main` already held features of 0.4.0, then merged into `main` | **released:** GitHub Release with `beam-web-0.3.2.zip`; notes [`docs/releases/0.3.2.md`](releases/0.3.2.md) |
| **0.4.0** | Local power, the rest of phase B: query language (84, 23, 27), SQL (28), the program `beam` with MCP (67, 66 step 1) and ready-made programs (160), smaller script results (50), import with review (61), compare (59), local releases of a model (56), large models (54), connections and images as in Archi (104, 105, 107, 108), imports in shared models (144), damaged files (159). Three-way merge (60) moved on | 2026-12-24, tag `v0.4.0` | **released:** GitHub Release with `beam-web-0.4.0.zip` and `beam` for three systems; notes [`docs/releases/0.4.0.md`](releases/0.4.0.md) |
| **0.4.1** | Security release: jArchi scripts run in a sandbox, sign-ins are limited (both from 75); connections in a circle were missing in the saved file (178) | 2026-12-25, tag `v0.4.1` on the release commit, built on `v0.4.0` because `main` already held features of 0.5.0, then merged into `main` | **released:** GitHub Release with `beam-web-0.4.1.zip` and `beam` for three systems; notes [`docs/releases/0.4.1.md`](releases/0.4.1.md) |
| **0.5.0** | Server for production: backup (72), observability and audit (74), hardening (75), privacy (76), REST API (65), `/mcp` (66), merging in the browser (177), save back to the opened file (63, added by the user on 2026-12-25) | 2026-12-25, tag `v0.5.0` | **released:** GitHub Release with `beam-web-0.5.0.zip`, `beam` for three systems and `beam-openapi-0.5.0.json`; notes [`docs/releases/0.5.0.md`](releases/0.5.0.md) |
| **0.5.1** | Fixes: the view over the tabs in low windows (219), keys behind dialogs, endless merge, reads of the store; the name Beam EA | 2027-01-02, tag `v0.5.1` | **released:** GitHub Release with the same files as 0.5.0; notes [`docs/releases/0.5.1.md`](releases/0.5.1.md) |
| **0.6.0** | A better user interface (epic E13, decided by the user on 2026-12-25): review and designs (201), then header (202), bottom panel (203), start (204), one look (205), dialogs (212); with narrow windows (163) and accessibility (83) | – | **next** |
| **0.7.0** | Branches: branches, folder-scoped branches, coArchi2 bridge, comments (E9) | – | planned |
| **1.0.0** | Stable formats and API, public repository, documentation complete; the user decides | – | open |

Between MINOR releases: PATCH releases for fixes (`0.2.1`, …) when a fix matters to users.

## Checklist for cutting a release

1. **Scope:** every story planned for the release is done (backlog "Done" tables), or moved to the
   next release in this file.
2. **Green:** CI green on the commit to be released (`.github/workflows/ci.yml`): Rust format,
   clippy, tests, scale benchmark; web build, WASM benchmark, typecheck, lint, format, i18n, UI
   tests. Browser benchmark (`npm run bench`) run and its numbers put into the notes.
3. **Archi check (local until 87):** open a model saved by the release build in Archi 5.10, one with
   images and one with every element type; Archi must accept both with the expected contents.
   `cd web && npm run build && node tools/release-models.mjs` writes both to `tests/models/`, then
   `tools/run-jarchi.ps1 -Script tests/probe-release-check.ajs -Model <file>` on each and on its fixture
   (`tests/fixtures/notation.archimate`, `tests/fixtures/expected/specializations.archimate`): the
   same contents plus the one added Goal.
4. **Version:** bump `Cargo.toml` (workspace) and `web/package.json`; in `CHANGELOG.md` rename
   `[Unreleased]` to `[X.Y.Z] - date`, add its opening sentences, start a new empty `[Unreleased]`,
   and update the compare links at the bottom. `cargo test` checks the numbers agree.
5. **Notes:** finish `docs/releases/X.Y.Z.md` from the changelog section: highlights, compatibility
   (Archi version tested, formats and their `beamFormat` versions), known limitations, numbers. The
   first line is `# Beam X.Y.Z` and links are absolute (`tests/version.rs` checks both).
6. **Merge and tag:** merge the release branch into `main` (pull request), tag `vX.Y.Z` on `main`,
   push the tag. If `main` already holds features, a PATCH release is built on the last release's tag
   instead: tag its release commit and merge that into `main` (as with 0.3.2).
7. **Publish:** the tag starts `.github/workflows/release.yml`: the full CI on the tagged commit, then
   the GitHub Release with the notes (without their first heading) and `beam-web-X.Y.Z.zip` + its
   `.sha256`, packed from the web app the UI tests ran against, and the programs from `programs.yml`, each with its
   `.sha256`, and the description of the REST API, `beam-openapi-X.Y.Z.json` + its `.sha256`. Check the release page, the
   ZIP, a program, and that the description is the one a server of this version has at `/api/v1/openapi.json`.
8. **After:** the handoff and the backlog point to the next release.

## Decisions (accepted by the user on 2026-10-19, `docs/DECISIONS.md`)

| # | Question | Decision |
|---|---|---|
| R1 | Tag the existing 0.1.0? | **Yes:** tag `v0.1.0` on commit `543bbd6` (where the changelog says 0.1.0 started), so 0.2.0 has a base to compare with |
| R2 | Release rhythm | **A MINOR release at the end of each roadmap phase** (0.2.0 = phase A, 0.3.0 = B, …), PATCH releases for fixes in between |
| R3 | Where releases appear | **GitHub Releases** of `mapmyenterprise/beam-ea` (until 2026-12-31 `beam`; moved from `smartRes1/beam` on 2026-10-20; private until the repository goes public with 0.3.0, story 30), with the web app as a ZIP; a hosted demo once the repository is public |
