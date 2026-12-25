# E10 · API, MCP and integrations

**Goal:** other tools and language models read, query and change Beam models through stable,
documented interfaces, and every change from outside goes through the **same command and
validation path** as an edit in the UI (one `Command` schema for UI sync, REST, MCP and scripts).

**Technology (proposed 2026-10-16,
`docs/architecture/research-2026-10-16-collaboration-api-ops.md` §B, §C):**
- **MCP** with the official Rust SDK `rmcp` (Apache-2.0), in two steps: first a local stdio
  program `beam-mcp` that works on `.archimate` files (needs only the core, so it can come
  early); later `/mcp` (Streamable HTTP, OAuth 2.1) inside the Beam server, on the same model
  actor as UI edits.
- **Public API**: REST + OpenAPI 3.1 (`utoipa`), a transactions endpoint, a server-sent-events
  change stream; webhooks later; no GraphQL or gRPC in v1.
- One schema source: `Command`, `Op` and `EditError` derive serde + OpenAPI + JSON Schema; a contract
  test runs the same command fixtures through WebSocket, REST and MCP.

## Open

### 66 · MCP server for language models · F · P2 · [~] step 1 done, step 2 open
- **Why:** language models (Claude and others) should be able to explore, analyse and change
  models: "which applications have no owner?", "model this target architecture", "check this view
  against our rules".
- **Step 1 is done** (2026-12-24) as `beam mcp <file>`: see "Done" below and `docs/mcp.md`. Left out, because it needs
  something else first: pictures of views (161), `create_draft_branch` (57).
- **Step 1, `beam-mcp` (stdio, local files):** a Rust binary on `rmcp` + `archimate-core`; opens an
  `.archimate` file; atomic saves (temp file + rename, `.bak`); refuses to save if the file changed
  on disk since loading; lossless round trip.
- **Tools** (few, task-shaped, concise by default, ids paired with names, cursor pagination):
  `model_overview`, `search`, `get_object`, `traverse` (depth ≤ 3, capped), `get_view` (plus an SVG
  render), `query` (23, once available), `validate`, `diff`; writes as **propose → commit**:
  `propose_changes` takes commands and returns a preview diff and the validation result without
  changing anything, `commit_changes` applies it as one labelled transaction; `undo_my_transaction`
  (own transactions only); `create_draft_branch` once branches exist (57) so a person reviews and
  merges agent work.
- **Step 2, `/mcp` in the server:** same tools; a tool call becomes a command on the model actor
  with `author = user`, `via = client`; scopes `model:read` / `model:write` / `model:admin`; viewers
  see only read tools.
- **Security** (prompt injection through model content is the main risk): model text only in
  structured data fields, never in tool descriptions; dry-run before commit; cap on objects per
  transaction; audit; no token passthrough; tokens checked for Beam's audience; never fetch URLs
  found in model content. Requirements NFR-MCP-* in `docs/requirements/non-functional.md`.
- **Acceptance:** a scripted session with an MCP client (MCP Inspector, Claude Code) explores the
  sample model, proposes and commits a change; the saved file opens in Archi (oracle); tool results
  stay under the token budget.

### 65 · Public REST API · F · P2 · [~] steps 1 and 2 done, step 3 open
- **Step 1, reading, is done** (2026-12-24, `docs/api.md`): personal access tokens (Access Tokens… in the account menu) and the
  reads `GET /api/v1/models`, `/models/{id}`, `/objects?type=&q=&property=&folder=&cursor=`, `/objects/{oid}`, `/views/{vid}` (JSON),
  `/export?format=archimate|oef|csv`, `/transactions?since=N`; errors as RFC 9457, limits, an OpenAPI document. Code:
  `crates/beam-server/src/v1.rs`. Left out, because it needs something else first: views as SVG (161), `/branches`, `/releases`,
  `/merges` (E9).
- **Step 2, writing, is done** (2026-12-24, `docs/api.md`, "Changing a model"): `POST /models/{id}/transactions` with
  `{ tx, label, commands, base, strict, dryRun }`, the scope `model:write` with a choice in the dialog, and **Undo Whole Change** in
  the History tab. Code: `v1::change`, `hub::Write`, `archimate_core::batch` (shared with MCP), `Store::append_request`; tests:
  `crates/beam-server/tests/v1_write.rs`, `web/e2e/tokens.spec.ts`. Decisions in `docs/DECISIONS.md`. Left out: 181, 182.
- **Step 3, events:** `GET /models/{id}/events` as server-sent events, `Last-Event-ID` is the version. The stream must end when
  the token, the account or the role does (`SessionWatch` does that for sessions).
- **Also open:** a program that reads `/transactions?since=N` cannot tell yet that a backup was restored and others took the model past N
  again (the sync protocol can since 171, by the mark of a version); the OpenAPI document attached to a release (API-1); `/mcp` is step 2 of 66 and takes the same tokens.
- **Depends on:** 46, 47, 69, 71.

### 182 · Undo over the REST API · F · P3 · [ ]
- **Why:** a program that finds out that its import was wrong can only send commands that say the opposite; its user can undo it as
  a whole only in a browser that had the model open (65, 181).
- **Acceptance:** a program undoes a transaction of the token's user, named by its version, with a `tx` of its own and the rules of
  `Authority::undo`; the answer says if something was left out because it is gone. The dry run works for it, too.

### 173 · Access tokens for some models only, and administrators see them · F · P3 · [ ]
- **Why:** today a token reads every model its user can open; whoever wants less makes an account for it. An administrator cannot
  see which tokens there are.
- **Acceptance:** a token can be limited to chosen models when it is made, and answers for the others as if they did not exist;
  administrators see name, owner, expiry and last use of every token (never the token) and can revoke it; the audit log (74) has
  both (since 74 it has every token made and revoked by its user, by id; the administrator's part is open).

### 161 · Pictures of views without a browser · F · P3 · [ ]
- **Why:** views in the documentation a pipeline builds, and a picture for the language model in `get_view`.
- The core computes the geometry (`render_view`), but the figures, fonts and icons are drawn by `web/src/render.ts`. Either the drawing moves
  into the core (one source for browser, command line and server; the text widths are the hard part) or a pipeline uses
  the web app in a headless browser.
- **Acceptance:** `beam export --format svg --view <id or name>`, the same picture as the browser's SVG export.

### 68 · Export to a graph database · F · P3 · [ ]
- For people who want Neo4j Bloom, graph data science and similar tools: export as a Cypher
  script (`MERGE`) and as Neo4j bulk-import CSV; optionally GraphML. A graph database is never the
  source of truth (`docs/DECISIONS.md` "Proposed").

### 22 · coArchi2 bridge · F · P3 · [ ]
- coArchi2 (Archi's rewritten git plug-in, 2026) stores Archi's own `model.archimate` + `images/`
  in git, with branches and tags, and a manifest of changed object ids in each commit message.
  Beam exports or mirrors a branch or release as such a repository and imports commits from Archi
  users as one transaction (merged with 60). Read the coArchi2 source for the manifest format before
  building. coArchi 1 (Grafico, one file per object) is no longer maintained: read-only at most.
- Also gives a plain-git backup of every model.

### 88 · WebMCP in the browser (experiment) · F · P3 · [ ]
- WebMCP (W3C community draft, Chrome/Edge origin trials in 2026) lets a web page offer tools to an
  agent in the browser. Beam could register the same tools backed by the WASM editor, without a
  server. Experiment only until browsers ship it.

### 89 · Webhooks · F · P3 · [ ]
- Signed webhooks for model changes, releases and merges (after the event stream of 65).

## Done

| # | Story | Proof |
|---|---|---|
| 67 | **Command-line tool `beam`**: `validate`, `export` (CSV, Excel, Open Exchange), `convert`, `query`, `diff`, `merge`; exit codes for pipelines, `--json`; Archi's option names as far as Beam can do the same (`docs/cli.md` lists the rest). Files are written whole or not at all. Not here: pictures of views (161), jArchi scripts (they need the browser's engine), reports (21, 33), programs to download (160) | `crates/beam-cli/tests/cli.rs` runs the real program: Archi's commands from `tests/fixtures/exchange/README.md` give Archi's files; `src/files.rs` |
| 160 | **Programs of `beam` with a release** (2026-12-24): Linux x86-64, Windows x86-64 and macOS arm64, with checksums and the licences of what is in them; `docs/cli.md` says how to install them, its pipeline uses them. Not signed (81) | `programs.yml` runs the tests of `beam-cli` on each system and starts the packed program, on Linux also in Alpine |
| 66.1 | **`beam mcp <file>`**: eight tools that look (`model_overview`, `search`, `get_object`, `traverse`, `get_view`, `query`, `validate`, `diff`) and three that change (`propose_changes`, `commit_changes`, `undo_my_transaction`); one file, `--read-only`, atomic saves with a backup, never over someone else's change (`docs/mcp.md`) | `crates/beam-cli/tests/mcp.rs` talks to the real program in both protocol revisions; MCP Inspector 2.18.0 by hand (list, search, propose); real Archi 5.10 opens an archive with images saved by a commit, with exactly the expected additions (`tests/probe-release-check.ajs`) |

jArchi-compatible scripts (E4) are the in-browser automation.
