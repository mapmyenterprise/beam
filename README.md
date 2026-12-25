# Beam

Better enterprise architecture modeling

<p align="center">
  <img src="docs/images/logo.png" alt="Beam logo" width="200"/>
</p>

A web-based **ArchiMate modeller**: a Rust core compiled to WebAssembly, with a Vite + TypeScript
UI that draws views as SVG, and an optional server for working on one model together. Beam reads
and writes Archi's native `.archimate` format and uses [Archi](https://www.archimatetool.com/) as
its reference implementation and test oracle.

**Website and app to try: <https://mapmyenterprise.github.io/beam/>** (English and German)

> Status: version 0.4.1 ([notes](docs/releases/0.4.1.md); what is in the first public release: [0.3.0](docs/releases/0.3.0.md); everything
> Beam does is in [`CHANGELOG.md`](CHANGELOG.md)). Early software: expect rough edges, and keep your `.archimate`
> files (Beam's autosave in the browser is a safety net, not a store).

## How it works, and where your data is

Beam runs inside your browser; the website only delivers the program. There are three ways to use it:

```mermaid
flowchart LR
  subgraph one["On your own"]
    f1["Your .archimate file"] <-->|open, save| b1["Beam in your browser"]
  end
  subgraph two["One after the other"]
    a2["Anna: Beam and her file"] <--> g["Git or a shared folder"]
    b2["Bob: Beam and his file"] <--> g
  end
  subgraph three["At the same time"]
    a3["Anna's browser"] <--> s[("Your Beam server")]
    b3["Bob's browser"] <--> s
  end
```

| | On your own | One after the other | At the same time |
|---|---|---|---|
| Your model is | on your computer | on your computer, and where you share the file | on your own server |
| Beam sends it to | nobody | nobody; you pass on the file | your server only |
| You need | a browser | a browser, and Git or a shared folder | a machine with Docker |
| Sign-in | none | none in Beam | an account on your server |

- **Saving** writes into the file you opened, in Chrome and Edge (on `main`, in the next release); if somebody else changed the file
  meanwhile, Beam asks and can merge. In other browsers, and in the released version, you get the file as a download.
- **A working copy** stays in this browser, so that a crash loses nothing; it is gone when you clear the browser's
  data, which you should do on a computer you share.
- **Git** works with the tools you use today: the model is an ordinary file. **Compare** shows what somebody else changed, and
  `beam merge3` (on `main`, in the next release) [merges two versions, also as Git's merge driver](docs/cli.md). Beam in the browser does
  not talk to Git itself yet ([story 195](docs/backlog/E03-files-import-export.md)).
- **Nothing is measured:** Beam has no telemetry and loads nothing from other servers.

## What works

- **Archi's files, without loss.** Beam reads and writes `.archimate` files and keeps what it does
  not model; real Archi opens what Beam writes.
- **Editing as Archi does it.** Models, views, the ArchiMate notation, relationship rules, the model
  tree, the Connect tool and Magic Connector, Format Painter, Specializations Manager, Legends,
  appearance settings and Manhattan routing, each checked against real Archi.
- **Analysis and scripting.** Graph queries ([a subset of openCypher](docs/query-language.md)), [SQL](docs/sql.md),
  Visualiser, Navigator, Validator, Find/Replace, table export (CSV, Excel), image and
  print output, and jArchi scripts that run in the browser.
- **Nothing lost.** Autosave keeps the open model in the browser; a History tab shows who changed
  what and restores old values.
- **Comparing.** What differs between the model and a file, or since it was opened or saved: a list
  of the changes with every field before and after, and changed views side by side.
- **Live collaboration with the Beam server.** Several people edit one shared model at the same
  time, see each other's selections and pointers, and work with roles (owner, editor, viewer). The
  server runs as one Docker container and stores models in SQLite.
- **English and German user interface.** Other languages can be added (see
  [`CONTRIBUTING.md`](CONTRIBUTING.md)).
- **Without the browser.** The program `beam` validates, converts, queries, compares and merges models on the
  [command line](docs/cli.md), and `beam mcp` gives language models [access to a model](docs/mcp.md), as the server does to shared ones.

Not built yet: branches, reports, Sketch and Canvas views. See the plan in
[`docs/RELEASES.md`](docs/RELEASES.md) and the [backlog](docs/BACKLOG.md).

## Quick start

**The web app, without a server** (models stay in the browser; you need Rust, Node.js LTS and the
`wasm32-unknown-unknown` target, see Prerequisites):

```sh
git clone https://github.com/mapmyenterprise/beam.git
cd beam/web
npm ci
npm run dev        # builds the WASM package and starts Vite; open the address it prints
```

Or download `beam-web-X.Y.Z.zip` from the
[latest release](https://github.com/mapmyenterprise/beam/releases/latest), unzip it and serve the
folder from any static web server (for example `python -m http.server`).

**The server, with Docker** (you need Docker with the compose plugin):

```sh
git clone https://github.com/mapmyenterprise/beam.git
cd beam
mkdir -p -m 700 secrets
printf '%s' 'a long password' > secrets/beam_admin_password
chmod 644 secrets/beam_admin_password   # the container's own user reads it
docker compose up -d --build
```

Open <http://localhost:8080> and sign in as `admin` with that password. For a team, HTTPS, backups
and upgrades see [`docs/operations/server.md`](docs/operations/server.md). Other programs read its models through
the [REST API](docs/api.md).

## Versions

Beam follows [Semantic Versioning](https://semver.org/) as `0.MINOR.PATCH` until 1.0. The Rust crates and the
web app share one version; [`CHANGELOG.md`](CHANGELOG.md) describes each one. The app shows its version in the
header and under "About Beam". Files Beam writes besides the `.archimate` file carry a format version
(`docs/DECISIONS.md`). Releases and how they are cut: [`docs/RELEASES.md`](docs/RELEASES.md).

## Layout

| Path | What it is |
|---|---|
| `crates/archimate-core/` | Model types, lossless `.archimate` read/write, view geometry. Plain Rust, no WASM deps. |
| `crates/archimate-wasm/` | `wasm-bindgen` API (`ArchiModel`) for the browser. |
| `crates/beam-mcp/` | The tools language models get, shared by `beam` and the server. |
| `crates/beam-cli/` | The program `beam`: the command line ([`docs/cli.md`](docs/cli.md)) and an MCP server for language models ([`docs/mcp.md`](docs/mcp.md)). |
| `web/` | Vite + TypeScript frontend; `src/pkg/` is generated by wasm-pack. |
| `tests/fixtures/` | Reference models **written by real Archi** (committed), used by Rust tests. |
| `tests/*.ajs` | jArchi scripts that build fixtures and probe models with real Archi. |
| `tools/` | `run-jarchi.ps1` / `run-jarchi.sh` (headless Archi runner, Windows / Linux), `clone-sources.ps1` / `.sh`, `archi-config.json`. |
| `knowledge/` | Knowledge base: `archi-internals/` (how Archi works, from its source) and jArchi quirks. |
| `sources/` | Shallow clones of Archi, jArchi, coArchi for reading (gitignored). |

## Prerequisites

- Rust (stable) with the `wasm32-unknown-unknown` target (wasm-pack comes via npm in `web/`)
  (on Windows the `x86_64-pc-windows-gnu` toolchain works without Visual Studio)
- Node.js LTS
- Only to create or regenerate test fixtures: Archi 5.10 with jArchi 1.12 (paths in
  `tools/archi-config.json`). `cargo test` reads the committed fixtures and does not need Archi.

## Run and test

```sh
cargo test                      # core and server tests, incl. round trip against Archi-written fixtures
cd web && npm ci
npm run dev                     # builds the WASM package (dev) and starts Vite
npm run build                   # release build into web/dist
npm run test:e2e                # release build + Playwright UI tests (headless Chromium)
```

All checks are listed in [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Archi as test oracle

Real Archi, run headless, is the judge of correctness. Its output is committed in `tests/fixtures/`:

```powershell
# regenerate a fixture with real Archi
powershell -ExecutionPolicy Bypass -File tools\run-jarchi.ps1 -Script tests\build-fixture-basic.ajs
# check that Archi accepts a file Beam wrote
powershell -ExecutionPolicy Bypass -File tools\run-jarchi.ps1 -Script tests\probe-model-info.ajs -Model <file>
```

On Linux: `tools/run-jarchi.sh -s tests/probe-model-info.ajs -m <file>`.

Close the Archi GUI first (workspace lock). Details: `knowledge/headless-cli.md`.

## Reading Archi's source

`powershell -File tools\clone-sources.ps1` (Linux: `tools/clone-sources.sh`) fetches the versions matching the oracle.
Start with `knowledge/archi-internals/README.md`.

## Contributing

Issues and pull requests are welcome. [`CONTRIBUTING.md`](CONTRIBUTING.md) explains how to build,
test, add a language and send a change; please read the [code of conduct](CODE_OF_CONDUCT.md).
Report security problems privately, as described in [`SECURITY.md`](SECURITY.md).

## License

MIT, see [`LICENSE`](LICENSE). Archi and jArchi are MIT-licensed as well; Beam's code is written
fresh, using Archi as a reference rather than copying it.

ArchiMate is a registered trademark of The Open Group. Beam is an independent project: it is not
affiliated with or endorsed by The Open Group or by the Archi project.
