# E5 · Analysis, queries and validation

**Goal:** answer questions about the model that Archi cannot: neighbours by depth, impact,
"which applications serve no process", property statistics; with a standard query language
(graph patterns) and SQL, results as table, graph and highlighted on views, usable from scripts,
the API and MCP.

**Technology (proposed 2026-10-16, `docs/architecture/review-2026-10-16.md` §6):** no graph database.
The in-memory model in the core is the graph; a small openCypher / ISO GQL **pattern subset**
runs directly on it with a derived index (84). SQL runs over the relational view `tables.rs` in
SQLite, a separate WASM module loaded on first use (28). A graph database is only an export target (68).

## Open

### 27 · Analysis / Navigator, the remaining part · F · P2 · [~]
- Done: Archi's Navigator (Down/Up rules, pin) and depth analysis (N1–N5, direction, relationship
  and element filters, select on view): `analysis.rs`, `tests/analysis.rs`, `analysis.spec.ts`.
- Done (2026-12-24, with 23.2): **Edit as Query** writes the depth analysis into the Query tab. The query finds the same
  concepts at the same depths for every setting; proof: 2,400 random analyses on random models in
  `web/unit/query-text.test.mjs`. Only its size differs: a table ends at 10,000 rows.
- Open: table and graph views of the result in the Analysis tab itself. Through the query they are there already (the table,
  and from it "Show in Visualiser"), so this may be enough: decide after use.

### 164 · SQL, ideas · F · P3 · [ ]
- A `graph_table('MATCH …')` function so SQL can call the graph matcher (the SQL/PGQ idea, as in PostgreSQL 19 and
  Oracle); charts of a result; SQL in scripts; saved queries as files (as in 23b).
- `LIKE`, `lower()` and `ORDER BY` that know letters beyond A to Z ("Ü"); ids of folders and figures as links.
- The release ZIP holds two scripts of the SQLite package that Beam never loads (0.26 MB, about 0.07 MB compressed).

### 23b · Graph queries, ideas · F · P3 · [ ]
- Attributes that only some types have (`accessType`, `strength`, `directed`, junction type, viewpoint), folders,
  derived relationships, parameters, `UNWIND`, `CASE`.
- Queries in a worker with a cancel button. Today a query stops the page for up to 1.2 s (the step limit); a worker needs its
  own copy of the model, kept up to date. Worth it if real models show longer times.
- Saved queries as files, to share them (as the Visualiser's presets); highlighting of the syntax; German texts for the
  core's messages (the kind of mistake is translated, the message is English).

### 221 · Queries over several models · F · P3 · [ ]
- **Why:** questions about a whole landscape: which models use the same application, what depends on it in all of them. Today a
  query runs on one model. Not needed yet (the user, 2027-01-01); it is here so that nothing gets in its way.
- **Rules to keep until then:** `docs/DECISIONS.md` "Decided 2027-01-01".
- **To design:** which models a query sees (the user's rights on the server count); the model as part of a result; the same id
  in two models (a copy, a branch, an import: same origin, maybe different content); the same real thing with two ids
  ("SAP" in two models), which needs a mapping somebody confirms.
- **Ways:** the query engine over several models in memory, or a graph database as a derived copy, filled by the export (68) and
  kept up to date by the REST API's events (65). Decide with real models and questions.
- **Related:** 53 (several models open), 68, 220.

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
| 23 | Graph queries with a standard pattern language, a read-only subset of openCypher / GQL. **The language** (23.1): `docs/query-language.md`. **The Query tab** (23.2): errors with their place and a one-click correction, a table that goes to the model (select, open, Select on View, Visualiser), CSV and clipboard, saved queries, marked after changes; `beam.query` for scripts. API and MCP use come with 65 and 66; ideas: 23b. Decisions: `docs/DECISIONS.md` (2026-12-23, 2026-12-24) | `graph_query/`; `tests/graph_query.rs` (every example of the reference), `tests/graph_query_random.rs` (equal to plain nested loops), `web/unit/graph-query.test.mjs`; `web/src/query-panel.ts`, `query-text.ts`, `web/unit/query-text.test.mjs`, `query.spec.ts`; PERF-5 and PERF-6 in `web/bench` |
| 28 | SQL over the model as tables, the second language of the Query tab: the tables of the table export, joins, `WITH`, window functions; loaded on first use, in a worker, with Stop; read-only; ids as links; errors in their place; CSV and Excel. Reference with tested examples: `docs/sql.md`. Engine: SQLite, chosen by measurement (`docs/DECISIONS.md`, 2026-12-24). Ideas: 164 | `tables::packed`, `web/src/sql/`; `web/unit/sql.test.mjs` (every table equal to the CSV export for every fixture, the examples, errors, reading only, limits), `sql.spec.ts`; large model in `web/bench/wasm.mjs`; sizes in `web/tools/size-check.mjs` |
| 42 | Visualiser: graph around the selection or the whole model, any depth, filters, three layouts, drill down, hide/pin, presets, Generate View; size limit | `visualiser.rs`, `tests/visualiser.rs` (Archi loads a generated view with the same bounds), `visualiser.spec.ts`, `knowledge/archi-internals/visualiser.md`. Ideas: 42b |
| 84 | Graph index and query engine foundation: the editor's `ModelIndex` (45) also keeps the concepts of each type and answers what a pattern matcher asks, in model order: `concepts_of` and `count_of` (types), `neighbours` (relationship types, direction), `outgoing(id).len()` / `incoming(id).len()`, `views_showing`, `folder_path`. Navigator, neighbourhood, Visualiser, Generate View, search, inspector, validator and rules use it. Design and what stays a walk: `docs/DECISIONS.md` (2026-12-23) | `index.rs`; `tests/index.rs` (after random edits, patches, undo and redo equal to a fresh index and to a walk over the model, order included); `examples/scale.rs`. Large model: 3 hops natively 85 ms → 0.01 ms; in WASM the validator 141 s → 0.9 s |
