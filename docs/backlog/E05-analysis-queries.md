# E5 · Analysis, queries and validation

**Goal:** answer questions about the model that Archi cannot: neighbours by depth, impact,
"which applications serve no process", property statistics; with a standard query language
(graph patterns) and SQL, results as table, graph and highlighted on views, usable from scripts,
the API and MCP.

**Technology (proposed 2026-10-16, `docs/architecture/review-2026-10-16.md` §6):** no graph database.
The in-memory model in the core is the graph; a small openCypher / ISO GQL **pattern subset**
runs directly on it with a derived index (84). SQL runs over the relational view `tables.rs` in a
separate WASM module loaded on first use (28). A graph database is only an export target (68).

## Open

### 23 · Graph queries with a standard pattern language · F · P2 · [~]
- **Why:** decided 2026-10-14: later, but before online collaboration; the analysis clicks (27)
  should generate a query the user can see and edit.
- **Acceptance (first subset):** `MATCH` with element-type labels and layer groups
  (`:ApplicationLayer`), relationship-type alternation `[:Serving|Flow]`, direction, quantified paths
  (GQL `{1,5}` and Cypher `*1..5`), `WHERE` on name, documentation and properties
  (`n.prop["Owner"]`), `OPTIONAL MATCH`, `RETURN`/`WITH`, `count`/`collect`, `ORDER BY`/`LIMIT`,
  shortest path; relationships usable as nodes (relationships on relationships exist); view
  membership `(e)-[:IN_VIEW]->(v:View)`. Read-only: changes stay commands. Query panel with error
  positions, results as table, select/highlight on views and in the Visualiser, saved queries,
  usable from scripts, API (65) and MCP (66).
- **23.1 done (2026-12-23), the language:** `archimate-core::graph_query`, reference with examples in
  `docs/query-language.md`, decisions in `docs/DECISIONS.md` (2026-12-23: parser, meaning, limits). All of
  the first subset, plus `DISTINCT`, `min`/`max`/`sum`/`avg`, `EXISTS { … }`, regular expressions, all
  shortest paths. In the browser `ArchiModel.graphQuery(query, options)`: columns and typed cells with ids,
  errors with their place in UTF-16 units and the nearest name. Proof: `tests/graph_query.rs` (the
  reference's examples, errors, broken queries, limits), `tests/graph_query_random.rs` (random patterns on
  random models give the rows of plain nested loops, in the same order), `web/unit/graph-query.test.mjs`;
  PERF-5 in `examples/scale.rs` and `web/bench/wasm.mjs`.
- **Open, 23.2:** query panel with error positions, results as table, select/highlight on views and in
  the Visualiser, saved queries, use from jArchi scripts; the UI's texts for the errors (the core gives codes and English
  messages). A query of ten million steps takes one to two seconds: a worker or a cancel button, if that
  turns out to be too long for the page (PERF-6).
- **Ideas for later:** attributes that only some types have (`accessType`, `strength`, `directed`, junction
  type, viewpoint), folders, derived relationships, parameters, `UNWIND`, `CASE`.
- **Language decision:** openCypher / GQL pattern syntax (D2, `docs/DECISIONS.md` 2026-10-16).

### 27 · Analysis / Navigator, the remaining part · F · P2 · [~]
- Done: Archi's Navigator (Down/Up rules, pin) and depth analysis (N1–N5, direction, relationship
  and element filters, select on view): `analysis.rs`, `tests/analysis.rs`, `analysis.spec.ts`.
- Open: the generated, editable query (needs 23); table and graph views of the result.

### 28 · SQL over the relational view of the model · F · P2 · [ ]
- **Why:** the user already analyses Archi's CSV with SQL (requested 2026-10-14).
- **Acceptance:** tables `elements`, `relations`, `properties`, `views`, `view_objects`,
  `view_connections`, `folders` (the same as the table export, `tables.rs`); SQL editor with results
  as table, saved queries, export of results as CSV/XLSX, charts later.
- **Technology:** a separate crate (`beam-sql`) loaded on first use. Spike DataFusion first
  (upstream tests a wasm32 build); acceptance gate is the compressed WASM size; fall back to GlueSQL
  or SQLite (`rusqlite` + `sqlite-wasm-rs`). Later a `graph_table('MATCH …')` function so SQL can
  call the graph matcher (the SQL/PGQ idea, as in PostgreSQL 19 and Oracle).

### 42b · Visualiser ideas · F · P3 · [ ]
- Edges to relationships (relationship-to-relationship), Archi's Manhattan router, auto-fit, a table
  of the graph, drawing big graphs on a canvas (WebGL) or in a worker instead of SVG.

### 116 · Generate View For… from the tree and the canvas (Ctrl+G) · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi offers it in the tree and on the canvas (`ED/views/tree/actions/GenerateViewAction`, `ED/diagram/actions/GenerateViewAction`): Dialog (`ED/tools/GenerateViewDialog`): name, viewpoint, "Add all available connections"; Layout (`GenerateViewCommand`): selected elements at x = 20, neighbours in columns from x = 170 (`knowledge/archi-internals/visualiser.md` §2). Beam generates only from the Visualiser graph.
- **Acceptance:** Menu entry and Ctrl+G for the selected elements; Archi's dialog; the view opens; Oracle: bounds and connections equal Archi's command (like `tests/probe-generated-view.ajs`).

### 119 · Validator: choose the checks; act on several issues · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `HV/preferences/ValidatorPreferencePage` has 8 switches. The Validator view is multi-select, and Reveal selects every object of the chosen issues (`ValidatorView.selectObjects`). Beam always runs all checks (`validator.ts`) and handles one row.
- **Acceptance:** Settings ▸ Validator with the 8 checkboxes; Output equals Archi's with the same switches (oracle: `tests/probe-validator.ajs` with the preferences set); Reveal on several issues selects all their objects, so all unused elements can be deleted at once (with 102).

## Done

| # | Story | Proof |
|---|---|---|
| 20 | Model validation: Archi's eight checkers with Archi's texts, order and categories; Validator tab; "Validate Model" in every context menu | `validator.rs`, `tests/validator.rs` (identical to Archi's own Validator run headless, `tests/probe-validator.ajs`), `validator.spec.ts` |
| 42 | Visualiser: graph around the selection or the whole model, any depth, filters, three layouts, drill down, hide/pin, presets, Generate View; size limit | `visualiser.rs`, `tests/visualiser.rs` (Archi loads a generated view with the same bounds), `visualiser.spec.ts`, `knowledge/archi-internals/visualiser.md`. Ideas: 42b |
| 84 | Graph index and query engine foundation: the editor's `ModelIndex` (45) also keeps the concepts of each type and answers what a pattern matcher asks, in model order: `concepts_of` and `count_of` (types), `neighbours` (relationship types, direction), `outgoing(id).len()` / `incoming(id).len()`, `views_showing`, `folder_path`. Navigator, neighbourhood, Visualiser, Generate View, search, inspector, validator and rules use it. Design and what stays a walk: `docs/DECISIONS.md` (2026-12-23) | `index.rs`; `tests/index.rs` (after random edits, patches, undo and redo equal to a fresh index and to a walk over the model, order included); `examples/scale.rs`. Large model: 3 hops natively 85 ms → 0.01 ms; in WASM the validator 141 s → 0.9 s |
