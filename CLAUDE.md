# CLAUDE.md

Guidance for Claude Code in this repository. **Start of a session: read `docs/HANDOFF.md`** (current state and next steps).

## What this is
**Beam**: a web ArchiMate modeller. Rust core (`crates/archimate-core`) compiled to WASM
(`crates/archimate-wasm`, wasm-bindgen), Vite + TypeScript UI (`web/`) rendering views as SVG.
`crates/beam-cli` is the program `beam`: the command line (`docs/cli.md`) and the MCP server `beam mcp` (`docs/mcp.md`).
**Archi** (Eclipse/EMF desktop tool) is the reference implementation; real Archi run headless via
jArchi is the **test oracle**.

## Sources of truth
- `knowledge/archi-internals/`: how Archi works, with citations into `sources/`. Read the
  relevant file **before** implementing a model, file-format, rendering or editing feature.
- `sources/archi` (release_5.10.0), `sources/jarchi` (v1.12.0), `sources/coarchi`, `sources/gef` (GEF Classic
  + Draw2d at tag R_3_29 = the bundles Archi 5.10 ships; zoom, snapping, anchors): read-only
  shallow clones (gitignored, `tools/clone-sources.ps1`, on Linux `tools/clone-sources.sh`). Never edit them.
- When the source and the knowledge files disagree, the source wins: fix the knowledge file.
- `tests/fixtures/*.archimate` are written by real Archi. They define correct output.

## Planning documents
- Parallel work (decided 2026-12-22): lanes in their own git worktrees and branches, each a pull
  request into `main`, tracked by the GitHub milestone `0.3.0 MVP` and one issue per story. A lane
  updates only its own stories and adds its `CHANGELOG.md` lines; `docs/HANDOFF.md` and "Next up"
  belong to the coordinating session.
- `docs/BACKLOG.md`: rules, epic list, "Next up", index of all stories; one file per epic in
  `docs/backlog/`. New ideas get the next free story number in their epic, typed `F`, `NF` or `Bug`.
- `docs/requirements/non-functional.md`: testable quality requirements (performance, security,
  backup, …). Check the affected ones when a story is done.
- `docs/architecture/`: the architecture review with the target architecture (one write path:
  command → ops → transaction), and the technology research behind it.
- `docs/DECISIONS.md`: decided, and "Proposed, waiting for the user".
- `docs/RELEASES.md`: the release plan and checklist; release notes grow in `docs/releases/X.Y.Z.md`
  while a release is built (user-visible changes still get their `CHANGELOG.md` line first).

## Rust/WASM rules
- `archimate-core` stays free of WASM/JS dependencies, so it can be tested with plain `cargo test`.
- **Lossless I/O:** anything not modelled goes into `extra_attrs` / `extra_children`. A load/save
  round trip of an Archi file must reproduce the same XML tree (attribute order aside);
  `crates/archimate-core/tests/roundtrip.rs` checks this.
- Follow Archi's naming: xsi:type names (`DiagramObject`, `Note`, `Group`, `Connection`) and EMF
  feature order on write.
- The JS boundary passes plain objects (serde-wasm-bindgen, maps as objects). Keep the model on
  the Rust side. Types crossing it get `#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]`;
  `cargo test -p archimate-core --features ts` writes them to `web/src/generated/` (commit them; CI checks).
- Toolchains: target `wasm32-unknown-unknown`; wasm-pack is an npm devDependency of `web/`, so it
  is never installed through cargo.
  - Windows: `stable-x86_64-pc-windows-gnu` (no Visual Studio; `cargo install wasm-pack` fails on GNU:
    no dlltool). Smart App Control is off on this machine; it blocks rustc otherwise.
    **WinLibs GCC (MSVCRT runtime)** for C dependencies such as the bundled SQLite and for `raw-dylib`
    crates (tokio, getrandom: they need its `dlltool` and `as`): winget id `BrechtSanders.WinLibs.POSIX.MSVCRT`.
    `cargo test` builds the server, so its `mingw64/bin` must be on `PATH` (shells opened before the install:
    `export PATH="/c/Users/peter/AppData/Local/Microsoft/WinGet/Packages/BrechtSanders.WinLibs.POSIX.MSVCRT_Microsoft.Winget.Source_8wekyb3d8bbwe/mingw64/bin:$PATH"`).
  - Linux: rustup stable (`rustup-init -y --profile minimal -c clippy -c rustfmt -t wasm32-unknown-unknown`,
    in `~/.cargo`; a fresh shell has it on PATH). A fresh checkout also needs `cd web && npm ci`
    and `npx playwright install chromium`. TS typecheck, lint and unit tests need `npm run wasm` first
    (`web/src/pkg` is generated, not committed).

## Commands
```sh
cargo test
cd web && npm run dev        # wasm-pack (dev) + vite
cd web && npm run build      # wasm-pack (release) + tsc + vite build
cd web && npm run test:e2e   # release build + Playwright UI tests (Chromium, headless)
cargo clippy --all-targets -- -D warnings && cargo fmt --check        # Rust lint and format
cd web && npm run typecheck && npm run lint && npm run format:check   # TS: src + e2e, ESLint, Prettier
cd web && npm run test:unit           # unit tests in Node (no browser), e.g. the ModelSession
cargo run --release --example scale   # scale benchmark: the large model against PERF-1/PERF-2
cargo test -p beam-server --features sqlite   # the server with SQLite compiled in (docs/operations/server.md)
cd web && npm run bench            # WASM + browser benchmark on the large model (PERF-1 in WASM, PERF-3/4)
```

## UI tests (Playwright)
- `web/e2e/*.spec.ts` drive the real UI in headless Chromium against the production build
  (`vite preview`, port 4173; `BEAM_PORT=4174` etc. when several checkouts test at once). Key
  screens are saved to `web/test-results/screens/`. **Look at them** after UI changes; that is how
  rendering mistakes get caught.
- Assert geometry from the figure's own attributes (`geom()` helper), not `boundingBox()`, which
  includes the hover outline.
- The model logic is oracle-tested in Rust; UI tests check that the canvas drives it correctly.

## Oracle workflow (jArchi, headless)
```powershell
powershell -ExecutionPolicy Bypass -File "tools\run-jarchi.ps1" `
  -Script "tests\<name>.ajs" [-Model "<file>.archimate"] -TimeoutSec 180
```
```sh
tools/run-jarchi.sh -s tests/<name>.ajs [-m <file>.archimate] -t 180   # Linux
```
- Only one headless Archi runs at a time on the machine: `run-jarchi.ps1` waits on a named mutex,
  so parallel lanes can call it safely (Windows; `run-jarchi.sh` has no lock yet).
- Linux setup (Archi, jArchi in `~/.archi/dropins`, the scripts folder): `knowledge/headless-cli.md`,
  section "Linux". Archi on Linux saves `.archimate` with LF, the committed fixtures are CRLF: check
  `git diff --stat` before committing a regenerated fixture (error-log 2026-10-23).
- To add a fixture, write a `tests/build-fixture-*.ajs` that builds the case with the jArchi API and
  saves to `tests/fixtures/`, run it, commit the output, and add a Rust test that reads it.
- To verify output, have Beam write a file, then load it in Archi with a probe script. Archi must
  accept it and report the expected contents.
- Archi rejects invalid ArchiMate relationships in `createRelationship`. Treat that as the
  specification (`knowledge/archi-internals/relationship-rules.md`).
- For jArchi script work, use the `jarchi-specialist` agent and the `jarchi-*` skills. Read
  `knowledge/jarchi-vs-javascript.md`, `engines-nashorn-vs-graal.md`, `headless-cli.md`, `error-log.md`.

## Golden rules for jArchi scripts
1. No Node/browser APIs in `.ajs` (no `require`, `fetch` or `setTimeout`). Use the jArchi globals and `Java.type`.
2. Headless-safe: no `selection`, no GUI dialogs (they hang the CLI until timeout).
3. Engine-portable: no `for each`, no `with`, no Nashorn-only builtins.
4. Write only to `tests/models/` (gitignored sandbox) or `tests/fixtures/` (committed fixtures).
5. Clear a specialization with `null`, never `""`.
6. Any traversal over composition relationships carries a visited set (self-loops exist).
7. Close the Archi GUI before a headless run (workspace lock).

## Every error becomes knowledge
When something fails (a jArchi script, an Archi quirk, a format surprise), fix it, then add an
entry to `knowledge/error-log.md` and harden the matching knowledge file. Format and modelling
findings go into `knowledge/archi-internals/`.

## Language and openness
- **English is the primary language** of Beam: UI texts, code, comments, commit messages, docs,
  knowledge files and decision records. New entries in `knowledge/` are written in English (older
  German parts are being translated, see `docs/BACKLOG.md`).
- UI texts go through language files so other languages can be added by contributors; English is
  the source, German the first translation.
- Versions: SemVer `0.MINOR.PATCH`, one number in `Cargo.toml` and `web/package.json`. Every user-visible change
  gets a line under `[Unreleased]` in `CHANGELOG.md` in the same commit (`tests/version.rs` checks the numbers).
- Beam is meant to be published as open source on GitHub (MIT). Record decisions in
  `docs/DECISIONS.md` with date, decision and reason, so others can follow them.
