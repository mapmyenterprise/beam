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

### 217 · Sign in to `/mcp` with OAuth · F · P3 · [ ]
- **Why:** ChatGPT's MCP apps know only OAuth or no sign-in at all, and everybody else has to copy a token. With OAuth the client opens
  Beam's sign-in in the browser, and the person says yes there.
- As the MCP specification has it: protected-resource metadata, authorization server metadata, PKCE, tokens bound to this server
  (NFR MCP-6). To decide first: an authorization server of Beam's own, or that of the identity provider once there is a sign-in with OIDC.
- **Acceptance:** Claude and ChatGPT connect with the address alone; the person sees which client gets which scope and can take it back
  under Access Tokens…; a token for another server is refused.

### 218 · What changed since a version, over MCP · F · P3 · [ ]
- **Why:** "what did the others change since yesterday?" For a file `diff` compares with the start of the session; on the server there are no
  sessions, and `diff` only shows proposals.
- **Acceptance:** a tool lists the last transactions (version, time, author, label) in pages, and `diff` compares two versions object by
  object, without loading more than the log since the older one.

### 200 · A position as `base` of a change over the REST API · F · P3 · [ ]
- **Why:** `base` is a number. After a backup was restored, a program can name a version that is another one now, and its strict change
  is carried out on a model it did not read. `since` and the events notice that since 65.
- **Acceptance:** `base` also takes a `position`; one the history does not have is `unknown-version`. The answer to a change has its
  `position`. A number works as before.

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
  source of truth (`docs/DECISIONS.md` "2026-10-16", D2).
- Keys are model id + object id; a relationship is a node as well, because ArchiMate relationships can end at relationships
  and edges in Neo4j cannot (`docs/DECISIONS.md` "Decided 2027-01-01"). Queries over several models: 221.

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
| 65 | **Public REST API** `/api/v1`: reading (2026-12-24), changing (2026-12-24) and events (2026-12-25), with personal access tokens. Server-sent events from `since` or `Last-Event-ID` on, which end with the token, the account or the role; a `position` tells a program that a backup was restored; the OpenAPI document is attached to each release. Left out: 161, 173, 181, 182, 200; `/branches`, `/releases`, `/merges` come with E9, `/mcp` is step 2 of 66 | `docs/api.md`; `crates/beam-server/src/v1.rs`, `v1/events.rs`, `archimate_core::batch`; `tests/v1.rs`, `tests/v1_write.rs`, `tests/v1_events.rs`, `web/e2e/tokens.spec.ts`; `docs/DECISIONS.md` |
| 67 | **Command-line tool `beam`**: `validate`, `export` (CSV, Excel, Open Exchange), `convert`, `query`, `diff`, `merge`; exit codes for pipelines, `--json`; Archi's option names as far as Beam can do the same (`docs/cli.md` lists the rest). Files are written whole or not at all. Not here: pictures of views (161), jArchi scripts (they need the browser's engine), reports (21, 33), programs to download (160) | `crates/beam-cli/tests/cli.rs` runs the real program: Archi's commands from `tests/fixtures/exchange/README.md` give Archi's files; `src/files.rs` |
| 160 | **Programs of `beam` with a release** (2026-12-24): Linux x86-64, Windows x86-64 and macOS arm64, with checksums and the licences of what is in them; `docs/cli.md` says how to install them, its pipeline uses them. Not signed (81) | `programs.yml` runs the tests of `beam-cli` on each system and starts the packed program, on Linux also in Alpine |
| 66.2 | **`/mcp` on the server** (2026-12-25): the tools of `beam mcp` for the shared models of the token's user, plus `list_models`; Streamable HTTP without sessions, both revisions; the tokens, scopes, limits and the way of writing of `/api/v1`; proposals bound to user and model, committed only if they still come to the same change; a setting to switch it off. The tools are in the crate `beam-mcp`, for both. Tests with the client of `rmcp` against a running server. Open: OAuth (217), changes since a version (218), pictures (161), drafts (57) |
| 66.1 | **`beam mcp <file>`**: eight tools that look (`model_overview`, `search`, `get_object`, `traverse`, `get_view`, `query`, `validate`, `diff`) and three that change (`propose_changes`, `commit_changes`, `undo_my_transaction`); one file, `--read-only`, atomic saves with a backup, never over someone else's change (`docs/mcp.md`) | `crates/beam-cli/tests/mcp.rs` talks to the real program in both protocol revisions; MCP Inspector 2.18.0 by hand (list, search, propose); real Archi 5.10 opens an archive with images saved by a commit, with exactly the expected additions (`tests/probe-release-check.ajs`) |

jArchi-compatible scripts (E4) are the in-browser automation.
