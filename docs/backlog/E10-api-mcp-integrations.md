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

### 66 · MCP server for language models · F · P2 · [ ]
- **Why:** language models (Claude and others) should be able to explore, analyse and change
  models: "which applications have no owner?", "model this target architecture", "check this view
  against our rules".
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

### 65 · Public REST API · F · P2 · [ ]
- **Acceptance:** reads `GET /api/v1/models`, `/models/{id}`, `/models/{id}/objects?type=&q=&folder=&cursor=`,
  `/objects/{oid}`, `/views/{vid}` (JSON or SVG), `/export?format=archimate|oef|csv`,
  `/transactions?since=N`; writes `POST /models/{id}/transactions` with
  `{ tx, base, label, commands, dryRun }` (the `tx` id is the idempotency key; validation errors as
  RFC 9457 problem+json with the `EditError` codes; 409 when the model moved on in strict mode);
  `GET /models/{id}/events` as server-sent events; `/branches`, `/releases`, `/merges` with E9;
  personal access tokens (scoped, expiring, stored hashed); OpenAPI document generated at build time
  and published per release.
- **Depends on:** 46, 47, 69, 71.

### 67 · Command-line tool `beam` · F · P2 · [ ]
- **Why:** checks and conversions in pipelines without a browser: validate a model in CI, export
  CSV/OEF/images, run a query or a jArchi-compatible script, compare two files.
- **Acceptance:** `beam validate | export | convert | query | diff | merge` on `.archimate` files,
  same core as the browser; exit codes for CI; shares the binary or crate with `beam-mcp`.
- **Parity audit 2026-12-22** (`docs/architecture/parity-audit-2026-12-22.md`): accept Archi's command-line option names (`--loadModel`, `--csv.export`, `--xmlexchange.export`, `--importModel`, `--html.createReport`, `--jasper.*`) so existing Archi pipelines keep working.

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

Nothing yet. jArchi-compatible scripts (E4) are the in-browser automation available today.
