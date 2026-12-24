# E12 · Engineering, quality and open source

**Goal:** a project others can build, test, trust and contribute to: automatic checks on every
change, measured performance, safe dependencies, clear releases, English documentation.

## Open

### 77 · Continuous integration · NF · P1 · [~]
- **Why:** there is no CI; all checks run by hand on one Windows machine.
- **Acceptance:** GitHub Actions on every push and pull request: `cargo test`, `cargo clippy -D
  warnings`, `cargo fmt --check`, `npm run typecheck`, ESLint (78), `node tools/i18n-check.mjs`,
  Playwright UI tests on the release build (screenshots kept as artefacts), the scale benchmark (80)
  against its budget. Linux runners; Windows only where needed. Oracle tests that need real Archi
  stay local until 87.
- **Done (2026-10-16):** `.github/workflows/ci.yml` with every check above: job `rust` on Linux
  (fmt, clippy for host and WASM, tests, scale benchmark with `BEAM_BUDGET_FACTOR=3`), job `web` on
  Windows (build, typecheck incl. tests, ESLint, Prettier, i18n, Playwright; screenshots and report
  as an artefact). The UI tests run on Windows because some check text layout that depends on the
  fonts they were written with.
- **First runs (2026-10-19):** the first run failed Prettier on every TypeScript file: the Windows
  runner checks out with CRLF (`core.autocrlf`). Fixed with `* text=auto eol=lf` in `.gitattributes`
  (error log 2026-10-19). Run 39284937994 green: Rust job (all tests, PERF-2 0.31 s) and web job
  (105 UI tests in 3.7 min on Windows). **Open:** branch protection once the repository is public.

### 79 · Unit tests for the TypeScript side · NF · P2 · [~]
- Unit tests in Node with the WASM package (`initSync`) for the `ModelSession` (48), command builders,
  the jArchi runtime (DOM-free, 880 lines, tested only through the browser today) and later the sync
  client.
- **Started (2026-10-16, with 48):** `web/unit/*.test.mjs` with Node's own test runner (no Vitest
  needed: Node 24 runs the TypeScript sources by stripping types), `npm run test:unit`, in CI. First
  file: the `ModelSession`. Open: the jArchi runtime.

### 80 · Scale benchmarks and performance budgets · NF · P1 · [~]
- **Why:** performance problems show up only with big models (45, 54), and nobody notices until a
  user's browser freezes (it happened with the Visualiser, 2026-10-15).
- **Acceptance:** a generator for models of 1k / 10k / 50k elements with relationships, views,
  properties (deterministic seed); Rust benchmarks for load, save, commands, diff, query; a browser
  benchmark for open, edit, select, drag; budgets from `docs/requirements/non-functional.md` checked
  in CI (77) with a tolerance.
- **Done (2026-10-16, with 45):** `crates/archimate-core/examples/scale.rs` builds the large model
  (50k elements, 50k relationships, 500 views, 30k objects, 15k connections) one command at a time
  and times commands, delete, undo, redo, validation, save and load; it checks PERF-1 (native) and
  PERF-2 and exits with 1 on a miss (`cargo run --release --example scale`).
- **Done (2026-10-16):** `web/bench/wasm.mjs` runs the same commands through the WASM package in
  Node (PERF-1 in WASM, enforced; times the calls the UI makes after every change) and writes the
  model; `web/bench/browser.spec.ts` opens it in the real UI and times opening (PERF-3), select,
  rename, drag frame and drop (PERF-4) with the browser's Event Timing and Long Animation Frames
  APIs; met budgets are enforced, open ones reported (`npm run bench`). CI runs the Rust and WASM
  benchmarks. Found bug 91 on its first run. **Open:** properties and nesting in the generated
  model, diff and query benchmarks (with 49, 23), the browser benchmark in CI once PERF-3/4 are met;
  a steadier PERF-1 check: on 2026-10-19 one of four local runs failed with undo p99 5.26 ms (budget
  5 ms; the others 3.1–3.7 ms), because p99 over 100 samples is one slow sample (a GC pause), so use
  more samples or p95.

### 92 · Releases: process, notes and a release workflow · NF · P1 · [x]
- **Why:** the user asked to plan releases and release notes (2026-10-16); 0.1.0 is in the changelog
  but was never tagged, and 0.2.0 collects a lot of work.
- **Done (2026-10-16):** `docs/RELEASES.md` (what a release is, the plan 0.1.0 → 1.0.0 by roadmap
  phase, the checklist, decisions R1–R3 for the user); release notes drafted in
  `docs/releases/0.2.0.md`, kept up to date while phase A finishes.
- **Decided (2026-10-19):** the user accepted R1–R3; `v0.1.0` is tagged on `543bbd6` and pushed.
- **Done (2026-10-19, the user chose "release workflow first"):** `.github/workflows/release.yml` on a
  `v*` tag runs `ci.yml` (now also a called workflow; it keeps `web/dist` on a tag), checks the tag
  against `Cargo.toml`, packs the tested web app as `beam-web-X.Y.Z.zip` + `.sha256`, and creates the
  GitHub Release from `docs/releases/X.Y.Z.md`. `tests/version.rs` checks that the notes of the current
  version exist, are final (`# Beam X.Y.Z`) and link absolutely. The web app builds with relative asset
  URLs (`base: "./"`), so the ZIP runs from any folder. `web/tools/release-models.mjs` and
  `tests/probe-release-check.ajs` make the Archi check (checklist step 3) repeatable.
- **Done (2026-10-20):** 0.2.0 cut with the checklist: PR #1 merged into `main` (`acaf8a4`), tag
  `v0.2.0`, release run 39399092829 published the GitHub Release with `beam-web-0.2.0.zip`; the
  downloaded ZIP checked (checksum, contents, opens from a subfolder).

### 81 · Dependency and supply-chain hygiene · NF · P2 · [ ]
- `cargo-deny` (licences compatible with MIT, advisories, duplicate versions, sources),
  `cargo audit`, `npm audit`; Renovate or Dependabot; an SBOM (CycloneDX) per release; pinned
  versions (already the rule for scripts); signed release artefacts and container images later
  (with 73); OpenSSF Scorecard once public. The release ZIP carries `LICENSE` and the Archi hints
  attribution (92) but not yet the licence notices of the bundled npm and Rust dependencies (the
  minifier drops their comments): generate a third-party notices file per release.

### 30 · Open-source readiness · NF · P2 · [x] 2026-12-23
- Translate the remaining German parts of `knowledge/` to English; `CONTRIBUTING.md` (how to build,
  test and use the Archi oracle; how to add a UI language); issue and pull-request templates; code
  of conduct; security policy (`SECURITY.md`: how to report a vulnerability); then the public repo.
  Decided 2026-10-14. **When (decided 2026-12-22):** part of phase B; the repository becomes public
  with release 0.3.0.
- **Done (2026-12-23):** `CONTRIBUTING.md`, `SECURITY.md` (private vulnerability reporting),
  `CODE_OF_CONDUCT.md`, `.github/ISSUE_TEMPLATE/` (bug report, feature request, config) and
  `.github/pull_request_template.md`; the README for 0.3.0 (what works, quick start for the web app
  and the server, contributing, trademark notice); `knowledge/patterns.md`, `api-cheatsheet.md`,
  `headless-cli.md`, `jarchi-vs-javascript.md`, `engines-nashorn-vs-graal.md`, `tests/MODELS.md` and the
  comments of two scripts translated. The old German entries of `knowledge/error-log.md` are story 149.
  Private vulnerability reporting must be switched on in the repository settings (Security tab) when
  it becomes public.

### 86 · Architecture documentation · NF · P2 · [ ]
- A short architecture description kept current (building blocks, the write path, data flows,
  deployment), starting from `docs/architecture/review-2026-10-16.md` §5; decisions stay in
  `docs/DECISIONS.md`; the knowledge files stay the source for Archi's behaviour.

### 87 · Archi oracle in CI · NF · P3 · [ ]
- Real Archi 5.10 + jArchi headless in a Linux container (Xvfb), so the oracle tests run on every
  pull request, not only on the maintainer's machine. Archi and jArchi are MIT; check the jArchi
  distribution terms.

### 141 · MVP acceptance against Archi · NF · P1 · [x] 2026-12-23
- The last step of the MVP (0.3.0), after all lanes are merged (2026-12-22).
- **Why:** the goal is "works like the original Archi, plus collaboration"; the end of the MVP must show
  it, not assume it.
- **Acceptance:** a second parity audit against Archi 5.10 on `main` (what the first audit found is
  closed or consciously deferred); a scripted multi-user session (three users, every MVP feature) on the
  Docker image whose export real Archi opens with 0 errors and the expected contents; all checks of
  CLAUDE.md green, including the benchmarks against the NFRs; the release checklist of
  `docs/RELEASES.md` for 0.3.0.
- **Done 2026-12-23:** second look at the audit (every P1 finding closed, the rest deferred on purpose,
  `docs/architecture/parity-audit-2026-12-22.md`). The three-user session runs on the Docker image in CI
  (`crates/beam-server/tests/archi_session.rs`); real Archi 5.10 opened its export: 0 errors, 0 warnings,
  ModelChecker OK, 16 elements, 10 relationships, 4 views, legend, specializations and images as sent.
  The two release-check models match their Archi-written originals but for the added Goal. Benchmarks:
  PERF-1 and PERF-2 met (0.55 s of 2 s on a throttled laptop), REL-2 met (0.17 s of 5 s); PERF-3 and PERF-4
  stay open for models of 50,000 elements (54), as in 0.2.0.

### 149 · Translate the old German entries of knowledge/error-log.md · NF · P3 · [ ]
- Found while doing story 30 (2026-12-23); not part of the MVP.
- **Why:** English is the project's language; the older entries of `knowledge/error-log.md` are still German.
- **Acceptance:** every entry in English, with its date, citations, code and links unchanged; links to its headings still work.

### 151 · Website with the app to try · F · P1 · [x] 2026-12-23
- Asked for by the user on 2026-12-23: only what matters, in English and German.
- `site/` (plain HTML and CSS, no script, no request to other sites), published by `.github/workflows/pages.yml`
  with the latest release's web app under `app/`. Change both languages together. Screenshots:
  `node tools/site-shots.mjs` in `web/`. The user guide stays story 131.

### 179 · Three UI tests are close to their time limit · NF · P3 · [ ]
- Found while doing 148 (2026-12-24): on a busy machine they went over 30 s in one full run and passed in the next.
- `scripts.spec.ts` "script errors are reported": `runAndWait` waits 20 s for a second information line, which a script that
  stops with an error never writes; the end of the script ("finished" or "stopped") is what it should wait for.
- `accounts.spec.ts` "an owner shares by invite link" and `collab-server.spec.ts` "a change in one window appears in the
  other" take 22 to 29 s then, and stood still while the last browser context closed. The cause of that is not known.
- **Acceptance:** each takes less than half its limit with two workers beside other work, without a higher limit.

## Done

| # | Story | Proof |
|---|---|---|
| 78 | Lint and formatting: `cargo clippy -D warnings` clean (host and WASM), rustfmt (`rustfmt.toml`, the project's long-line style); ESLint 10 + typescript-eslint with type information for the UI and the tests (`no-floating-promises` on; `no-unsafe-*` on since 51, except for the jArchi runtime's script values and the tests; reasoned exceptions in `web/eslint.config.js`); Prettier for TypeScript (CSS and HTML keep their compact layout); `npm run typecheck` also checks the UI tests | `cargo clippy`, `cargo fmt --check`, `npm run typecheck`, `npm run lint`, `npm run format:check`; all green, 105 UI tests unchanged (2026-10-16) |
| 148 | Flaky test "a crashed tab loses nothing autosaved". The app was right. For a crash made with CDP's `Page.crash`, Windows writes an error report first and keeps the process until that is done, 13 to 30 s on a busy machine, and only for some of many crashes. The test ends the renderer process itself now, as abruptly, and Chromium knows it within 0.1 s | `autosave.spec.ts`: with `Page.crash` 3 of 20 runs failed with 4 workers, now 40 of 40 pass; `knowledge/error-log.md` 2026-12-22 |
| 34 | Versioning of Beam: SemVer `0.MINOR.PATCH`, one version for crates and web app, `CHANGELOG.md`, version in the UI; `beamFormat` for everything Beam writes besides the Archi file | `crates/archimate-core/tests/version.rs`, `workbench.spec.ts`, rule in `docs/DECISIONS.md`. The first tag `v0.1.0` waits for the user |
| – | Archi as test oracle: fixtures built by real Archi, Rust tests compare | `tests/build-fixture-*.ajs`, `tests/fixtures/`, `crates/archimate-core/tests/*_oracle.rs` |
| – | UI tests with screenshots (Playwright, production build) | `web/e2e/*.spec.ts`, 104 tests |
