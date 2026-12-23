# Contributing to Beam

Thank you for helping. Beam is a web ArchiMate modeller: a Rust core compiled to WebAssembly,
a Vite + TypeScript UI, and an optional server (`beam-server`). [Archi](https://www.archimatetool.com/)
is the reference implementation: where Beam and Archi disagree, Archi is right. Please read
[`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) first.

## Layout in one minute

| Path | What it is |
|---|---|
| `crates/archimate-core/` | Model, lossless `.archimate` read/write, editing rules. Plain Rust, no WASM or JS dependencies. |
| `crates/archimate-wasm/` | The `wasm-bindgen` API the browser calls. |
| `crates/beam-server/` | The collaboration server. |
| `web/` | The UI (Vite + TypeScript, views drawn as SVG). `web/src/pkg/` is generated and not committed. |
| `tests/fixtures/` | Models written by real Archi. They define correct output. |
| `knowledge/` | How Archi works, with citations into its source (`knowledge/archi-internals/`), and jArchi notes. |
| `docs/` | Backlog, decisions, architecture, releases, operations. |

`CLAUDE.md` holds the working rules of the project in short form. It is written for an AI
assistant, but it is accurate for people too.

## Build

You need Rust (stable, with the `wasm32-unknown-unknown` target) and Node.js (LTS). wasm-pack is an
npm dependency of `web/`: do not install it with cargo.

- **Linux and macOS:** install Rust with rustup and add the target
  (`rustup target add wasm32-unknown-unknown`).
- **Windows:** the project is developed with the `stable-x86_64-pc-windows-gnu` toolchain, which
  needs no Visual Studio. The server's dependencies and its bundled SQLite additionally need GCC,
  for example WinLibs (`winget install BrechtSanders.WinLibs.POSIX.MSVCRT`), with its `mingw64/bin`
  on `PATH`; see `docs/operations/server.md`.

```sh
cargo test                       # core and server tests (the web app is not needed)
cd web && npm ci                 # once
npm run dev                      # builds the WASM package (dev), starts Vite
npm run build                    # release build into web/dist
```

The server, from the repository root:

```sh
cd web && npm ci && npm run build && cd ..
cargo run --release -p beam-server --features sqlite
```

or as a Docker container: `docker compose up -d --build`. Configuration, accounts and upgrades are
in [`docs/operations/server.md`](docs/operations/server.md).

## Checks before a pull request

CI (`.github/workflows/ci.yml`) runs these. Run the ones that fit your change first.

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test -p beam-server --features sqlite      # the server with its SQLite store

cd web
npm run wasm                     # the TypeScript checks need the generated WASM package
npm run typecheck
npm run lint
npm run format:check
node tools/i18n-check.mjs        # UI texts without a German translation
npm run test:unit                # unit tests in Node, no browser
npx playwright install chromium  # once
npm run test:e2e                 # release build + UI tests in headless Chromium
```

- **Types shared with TypeScript** are generated from Rust. After changing an exported type run
  `cargo test -p archimate-core --features ts` and commit the changed files in `web/src/generated/`;
  CI fails when they are out of date.
- **UI tests** write screenshots of key screens to `web/test-results/screens/`. Look at them after a
  UI change. When several checkouts test at once, give each its own port: `BEAM_PORT=4174`.
- **Benchmarks:** `cargo run --release --example scale` and `cd web && npm run bench` check the
  performance requirements in `docs/requirements/non-functional.md`.

## The Archi test oracle

Archi's behaviour is checked against files written by real Archi, run headless with the jArchi
plug-in. Those files are committed in `tests/fixtures/`, and the Rust tests read them. So:

- **You do not need Archi to build Beam, run `cargo test` or send most changes.**
- You need Archi 5.10 with jArchi 1.12 only to add or regenerate a fixture, or to check that Archi
  opens a file Beam wrote. A new feature that Archi has should come with a fixture: a script
  `tests/build-fixture-<name>.ajs` builds the case with the jArchi API and saves it to
  `tests/fixtures/`. Commit the script and its output, and add a Rust test that reads it.

```sh
# Windows (PowerShell); close the Archi GUI first (workspace lock)
powershell -ExecutionPolicy Bypass -File tools\run-jarchi.ps1 -Script tests\build-fixture-basic.ajs
# Linux
tools/run-jarchi.sh -s tests/probe-model-info.ajs -m <file>.archimate -t 180
```

Setup (Archi location in `tools/archi-config.json`, jArchi in the dropins folder, Linux with Xvfb)
is in [`knowledge/headless-cli.md`](knowledge/headless-cli.md). The sources of Archi and jArchi are
read-only references: `tools/clone-sources.ps1` (Linux: `tools/clone-sources.sh`) clones them into
`sources/`, which git ignores. Start reading at
[`knowledge/archi-internals/README.md`](knowledge/archi-internals/README.md). The rules for jArchi
scripts (headless-safe, no Node or browser APIs) are in `CLAUDE.md` and `knowledge/`.

Two rules the tests rely on: a load and save round trip of an Archi file must give the same XML
tree (anything Beam does not model goes into `extra_attrs` / `extra_children`), and Archi's names
(`xsi:type`, feature order) are kept.

## Adding a UI language

English is the source language. A text is its own key: the UI calls `t("Delete from view")`, with
`{name}` for parameters, and a language file maps the English text to the translation.

1. Copy `web/src/i18n/de.json` to `web/src/i18n/<code>.json` (for example `fr.json`) and translate
   the values, not the keys. Keep the `{name}` placeholders. ArchiMate terms (element and
   relationship types, layers, viewpoints, `View`) stay English in every language.
2. In `web/src/i18n.ts` import the file, add the code and the language's own name to `LANGUAGES`,
   and add the table to `TABLES`.
3. `node tools/i18n-check.mjs <code>` (from `web/`) lists the texts the file still lacks. A missing
   text falls back to English.
4. Add a line to `CHANGELOG.md`.

The language follows the browser, and the picker in the header overrides it. The UI test
`web/e2e/i18n.spec.ts` requires `de.json` to be complete, so a change that adds UI text needs its
German line too.

## Backlog, decisions and the changelog

- Work is planned in [`docs/BACKLOG.md`](docs/BACKLOG.md) (rules, "Next up", index of all stories),
  with one file per epic in `docs/backlog/`. A new idea gets the next free story number in its epic,
  typed `F` (feature), `NF` (quality, engineering) or `Bug`. Please open an issue first for
  anything larger than a fix, so the maintainers can place it in the backlog.
- Decisions with their reasons are recorded in [`docs/DECISIONS.md`](docs/DECISIONS.md).
- Every user-visible change adds one line under `[Unreleased]` in [`CHANGELOG.md`](CHANGELOG.md),
  in the same commit. Beam uses SemVer as `0.MINOR.PATCH`, one number in `Cargo.toml` and
  `web/package.json` (`crates/archimate-core/tests/version.rs` checks it). Releases are described in
  [`docs/RELEASES.md`](docs/RELEASES.md).
- Quality requirements (performance, security, backup, ...) are in
  `docs/requirements/non-functional.md`. Check the ones your change affects.
- Something Archi or jArchi did that surprised you goes into `knowledge/error-log.md`; a format or
  behaviour finding goes into `knowledge/archi-internals/`.
- Write code, comments, commit messages and documentation in English.

## Pull requests

1. Fork the repository and branch from `main`.
2. Keep a pull request to one change. Add or update tests. For behaviour Archi has, test against a
   fixture as described above.
3. Run the checks above that fit your change, add the `CHANGELOG.md` line, and fill in the pull
   request template.
4. CI must be green. The Web job (UI tests on Windows) skips draft pull requests: mark the pull
   request ready for review to run it.

## Licence of contributions

Beam is licensed under the [MIT licence](LICENSE). By submitting a contribution you agree that it
is licensed under the same terms. Do not submit code you cannot license this way. Beam's code is
written fresh with Archi as a reference, not copied from it: read Archi's source to learn what it
does, and write your own code.
