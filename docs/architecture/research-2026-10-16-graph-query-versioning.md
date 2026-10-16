# Beam: graph query, graph database, versioning and merge. Technology research

Status as of 2026-10-16. Each status claim links to its source. "Unverified" means I could not confirm it from a primary
source (the project's repo, registry or official docs). Release dates come from GitHub release pages, crates.io or npm
unless noted otherwise.

## Summary of recommendations

| Question | Recommendation |
|---|---|
| A. Graph query | Write a **small Cypher/GQL pattern-matching interpreter in `archimate-core`** that runs directly on the in-memory `Model` (option ii). Do not embed a graph engine. |
| A. SQL | Put SQL in an **optional, lazily loaded crate** (`beam-sql`) over `tables.rs`. Start with a spike on **DataFusion**, and fall back to **GlueSQL** or **rusqlite + sqlite-wasm-rs** if the WASM size is too large. Later, add a `graph_table()` table function so SQL can call the graph matcher (the SQL/PGQ idea). |
| B. Graph DB | **Not needed.** Use the in-memory model with derived indexes. The server stores data in Postgres or SQLite. A graph DB is at most an export target (Cypher/CSV). |
| C. Versioning | **Build it in Beam**: a git-like commit DAG over snapshots plus op logs, with semantic three-way merge in the core. Use **coArchi2's repository layout** (`model.archimate` + `images/` in git) as the interchange and backup format. Do per-folder versioning as **scoped branches**, not as independently versioned folders. |
| D. Diff/merge/import | Two-stage matching: by id first, then by **type + name/property/neighbourhood similarity** with optimal assignment. Use a typed conflict taxonomy and **re-validate with `Rules::check` after every merge**. Treat repeated imports as **vendor branches** so they become real three-way merges. |
| E. ArchiMate 4 | ArchiMate 4 (C260) was published on 2026-04-27, but I found **no ArchiMate 4 exchange schema** and Archi 5.10 does not support ArchiMate 4. Keep the storage and diff layer metamodel-agnostic. |

---

## A. Graph query and SQL in Rust that also compiles to `wasm32-unknown-unknown`

### A.1 Embeddable engines

| Project | What it is | Licence | Latest release | WASM? | Maintained? | Fit for Beam |
|---|---|---|---|---|---|---|
| Kùzu | Embedded Cypher property-graph DB (C++) | MIT | v0.11.3; **repo archived 2025-10-10** ([GitHub](https://github.com/kuzudb/kuzu)) | had a WASM build | **No.** A forum post by the LadybugDB maintainer says the company was acquired by Apple (unverified, [Julia Discourse](https://discourse.julialang.org/t/kuzudb-or-general-graphdbs/133139)) | Dead end |
| LadybugDB | Community fork of Kùzu ("formerly Kuzu"), Cypher | MIT | v0.21.2, 2026-10-01 ([releases](https://github.com/LadybugDB/ladybug/releases), [crate `lbug`](https://crates.io/crates/lbug)) | Yes, `@ladybugdb/wasm-core` (npm package unpacked **108 MB** across variants, [npm](https://registry.npmjs.org/@ladybugdb/wasm-core/latest), [repo](https://github.com/LadybugDB/ladybug-wasm)) | Yes, active | Technically capable, but it is C++ (the Rust crate is FFI), the bundle is huge, it needs a full copy of the model, and the project is young after a disruptive fork |
| RyuGraph | Second Kùzu fork (Predictable Labs) | MIT | mentions v0.11.3, no dated release ([GitHub](https://github.com/predictable-labs/ryugraph)) | claims WASM bindings | small (147 stars) | Same objections, less momentum |
| CozoDB | Datalog relational-graph-vector DB (Rust) | MPL-2.0 | crate 0.7.6, 2023-12-11 ([crates.io](https://crates.io/crates/cozo)); last commit 2024-12-04 ([commits](https://github.com/cozodb/cozo/commits/main)) | Yes (in-memory only) ([README](https://github.com/cozodb/cozo)) | **Effectively dormant** | No: stale, and Datalog is unfamiliar to EA users |
| Oxigraph | RDF store + SPARQL 1.1/1.2 (Rust) | MIT OR Apache-2.0 | 0.5.11, 2026-09-02 ([crates.io](https://crates.io/crates/oxigraph), [releases](https://github.com/oxigraph/oxigraph/releases)) | Yes, npm `oxigraph` (8.2 MB unpacked, [npm](https://registry.npmjs.org/oxigraph/latest)) | Yes | Good engine, wrong paradigm: it needs an RDF mapping of ArchiMate, and SPARQL is a hard sell to architects. Possible later as a "linked data export" |
| SurrealDB | Multi-model DB with `RELATE` graph edges (Rust) | **BSL 1.1** core ([README](https://github.com/surrealdb/surrealdb)) | 3.3.4, 2026-10-13 ([crates.io](https://crates.io/crates/surrealdb)) | Yes, `@surrealdb/wasm` (mem/IndexedDB, [docs](https://surrealdb.com/docs/sdk/javascript/engines/wasm)) | Yes | No: not OSI open source, a second data model, and a large dependency |
| IndraDB | Graph DB library/server (Rust), no query language | MPL-2.0 | 4.0.0 on docs.rs; last activity unverified ([GitHub](https://github.com/indradb/indradb)) | not mentioned | Low activity (unverified) | No |
| GraphLite | "ISO GQL" embedded DB on sled (Rust) | Apache-2.0 | no tagged release; 28 commits ([GitHub](https://github.com/GraphLite-AI/GraphLite)) | not mentioned | Young, small | Interesting as GQL reference code, too immature to depend on |
| Trustfall | Query engine over *any* data via adapters (GraphQL-like syntax), Rust | Apache-2.0 | 0.8.1 ([crates.io](https://crates.io/crates/trustfall)) | Yes, browser playground runs in WASM ([GitHub](https://github.com/obi1kenobi/trustfall)) | Moderate | The adapter pattern is the closest existing design to option (ii), but the language is non-standard |

### A.2 Parsers and SQL building blocks

| Project | What it is | Licence | Latest | WASM? | Fit |
|---|---|---|---|---|---|
| `decypher` | Hand-written, error-resilient openCypher parser on `rowan`, typed AST, round-trip, serde | EUPL-1.2 / **MIT** / Apache-2.0 | 0.2.0-alpha.7, 2026-10-15 ([docs.rs](https://docs.rs/crate/decypher/latest)) | pure Rust (WASM not stated) | **Best parser candidate** (error recovery matters in an editor). Alpha with one maintainer, so pin or vendor it |
| `petgraph-decypher` | Runs a Cypher subset (MATCH/WHERE/RETURN/CREATE) on petgraph | same | 0.2.0 ([docs.rs](https://docs.rs/petgraph-decypher)) | pure Rust | Proof that option (ii) is small. No variable-length paths documented |
| `drasi-query-cypher` | Cypher parser used by Drasi continuous queries | Apache-2.0 | 0.3.6, 2026-05-22 ([crates.io](https://crates.io/crates/drasi-query-cypher)) | pure Rust | Solid fallback parser |
| `open-cypher` | Older pest-based parser | — | 0.1.1 (2022) ([docs.rs](https://docs.rs/open-cypher)) | — | Stale |
| ISO GQL parser in Rust | — | — | none found. Only an ANTLR4 grammar exists ([TuGraph gql-grammar](https://github.com/TuGraph-family/gql-grammar)) | — | Unverified absence |
| `ascent` | Compile-time Datalog in Rust macros | MIT | 0.8.1, 2026-08-29 ([crates.io](https://crates.io/crates/ascent)) | pure Rust | Good for **internal** rules (derived relationships, impact closure), not as a user language |
| Apache DataFusion | SQL query engine on Arrow (Rust) | Apache-2.0 | active, monthly releases | **Upstream CI checks a `wasm32-unknown-unknown` build** of `datafusion` (default features off), `-sql`, `-physical-plan`, etc. ([wasmtest](https://github.com/apache/datafusion/tree/main/datafusion/wasmtest)) | Strongest SQL; binary size not measured (unverified, likely several MB) |
| GlueSQL | Pure-Rust SQL engine with pluggable storage traits | Apache-2.0 | 0.20.0, 2026-08-30 ([crates.io](https://crates.io/crates/gluesql)) | Yes | Light; a custom `Store` can read Beam's tables directly. Weaker optimizer |
| Turso (formerly Limbo) | SQLite rewrite in Rust | MIT | 0.8.3 stable / 0.9.0-pre.1, 2026-10-15 ([crates.io](https://crates.io/crates/turso)); "pre-1.0" ([GitHub](https://github.com/tursodatabase/turso)) | Yes (browser via WASM) | Promising, still beta |
| rusqlite + `sqlite-wasm-rs` | Real SQLite C library for `wasm32-unknown-unknown` | MIT | rusqlite 0.40.x enables the backend by default on that target ([docs.rs](https://docs.rs/crate/rusqlite/latest), [sqlite-wasm-rs](https://docs.rs/sqlite-wasm-rs)) | Yes | Most familiar dialect and small. Needs a C→wasm toolchain or a prebuilt lib (check on the GNU/Windows machine, unverified) |
| SQLite WASM (official, JS) | sqlite3.wasm + OPFS VFS | public domain / Apache-2.0 wrapper | 3.53.4 ([npm](https://registry.npmjs.org/@sqlite.org/sqlite-wasm/latest), [news](https://sqlite.org/wasm/doc/tip/news.md)) | Yes | JS side, so it breaks "model stays in Rust" |
| DuckDB-WASM | Analytical SQL in the browser | MIT | client 1.5.6 per docs ([DuckDB docs](https://duckdb.org/docs/lts/clients/wasm/overview)); npm unpacked 149 MB | Yes (4 GB memory cap) | JS side, heavy |
| DuckPGQ | SQL/PGQ (`GRAPH_TABLE`) extension for DuckDB | MIT | 1.0.0 community extension ([descriptor](https://github.com/duckdb/community-extensions/blob/main/extensions/duckpgq/description.yml)); **not available for DuckDB 1.5.x, needs 1.4.4** ([DuckDB guide](https://duckdb.org/docs/current/guides/sql_features/graph_queries.html)); "research project, work in progress" ([duckpgq.org](https://duckpgq.org/)) | Descriptor excludes no platforms, so WASM builds may exist; **working in DuckDB-WASM is unverified** | Not a foundation |
| Polars | DataFrame engine | MIT | — | Only an unofficial alpha browser package ([npm](https://www.npmjs.com/package/@pola-rs/browser)); official wasm32 support unverified | No |

### A.3 Standards: is GQL or SQL/PGQ realistic now?

| Standard / engine | Status |
|---|---|
| ISO/IEC 39075:2024 (GQL) | Published 2024-04; **Technical Corrigendum 1 published 2026-07-31** ([DIN Media](https://www.dinmedia.de/en/standard/iso-iec-39075-technical-corrigendum-1/405120154)); a revision is at CD stage ([UNE](https://www.une.org/encuentra-tu-norma/busca-tu-norma/iso?c=093701)) |
| Neo4j (Cypher 25) | Supports "most mandatory GQL features" ([conformance](https://neo4j.com/docs/cypher-manual/25/appendix/gql-conformance/)) |
| Google Spanner Graph | Implements both GQL and SQL/PGQ ([docs](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)) |
| Oracle 23ai | SQL/PGQ `GRAPH_TABLE`, one of the first commercial implementations ([Oracle blog](https://blogs.oracle.com/database/property-graphs-in-oracle-database-23ai-the-sql-pgq-standard)) |
| PostgreSQL 19 | SQL/PGQ committed 2026-03-16 ([depesz](https://www.depesz.com/2026/07/31/waiting-for-postgresql-19-sql-property-graph-queries-sql-pgq/)); **19 RC1 released 2026-10-15** ([postgresql.org](https://www.postgresql.org/)) |
| Apache AGE | openCypher in Postgres; 1.7.0 (2026-01-21, PG18) ([release notes](https://age.apache.org/release-notes)); 1.8.0 per EDB, 2026-08 ([EDB](https://www.enterprisedb.com/docs/pg_extensions/apache_age/rel_notes/apache_age_1.8.0_rel_notes/)) |
| Memgraph / FalkorDB | Cypher, not GQL. Memgraph v3.13.2 (2026-10-09, BSL; [releases](https://github.com/memgraph/memgraph/releases)); FalkorDB SSPLv1 ([licence](https://docs.falkordb.com/References/license.html)) |

The *pattern* syntax `(a:Label)-[r:TYPE]->(b)` is shared by Cypher, GQL and SQL/PGQ, and it is safe to adopt today. Full GQL
conformance (sessions, graph types, catalog) is irrelevant for Beam.

### Recommendation A

**Option (ii): own Cypher/GQL subset interpreter over the `Model`, in `archimate-core`.**

- **Size and purity.** A parser plus executor is roughly 2–4k lines of pure Rust, a few hundred KB of WASM, and no JS
  dependencies. It passes `cargo test` and runs unchanged on the server.
- **No sync cost.** The graph is the model. Build a `GraphIndex` (id → dense index, adjacency lists per relationship type
  in and out, elements by type, view membership) lazily and keyed by the model's version counter. For 50k objects a rebuild
  takes milliseconds. Later, update it incrementally from `Op`s.
- **Determinism.** Iterate in document order or id order, so results are stable, which matters for tests and the oracle.
- **ArchiMate semantics.** You can add built-ins that no generic engine has: `derived` relationships (the ArchiMate
  derivation rules, possibly implemented with `ascent`), view membership (`(e)-[:IN_VIEW]->(v:View)`),
  `(r:Relationship)` treated as a node (relationships on relationships exist), folder paths and specializations.
- **Subset to implement first:** `MATCH` with labels (element types, abstract groups such as `:ApplicationLayer`),
  relationship-type alternation `[:Serving|Flow]`, direction, **quantified paths** (accept the GQL form `{1,5}` and the Cypher
  sugar `*1..5`), `WHERE` on name, documentation and properties (`n.prop["Owner"]`), `OPTIONAL MATCH`, `RETURN`/`WITH`,
  `count/collect`, `ORDER BY`/`LIMIT`, and `shortestPath`. Make it read-only; modifications stay in the `Editor` (it could
  later return ids for a bulk command).
- **Parser:** prototype with `decypher` (MIT option, error recovery for the query editor). If its alpha API moves too
  much, use `drasi-query-cypher` or a hand-written recursive-descent parser for the subset. Keep the AST Beam's own so the
  parser can be swapped.

**Why not (i):** the only embedded Cypher engine with WASM (LadybugDB) is C++, needs a 100 MB-class npm bundle, keeps a
second copy of the model in sync, and comes from a codebase whose original project was archived a year ago. SurrealDB is
BSL, Cozo is dormant, and Oxigraph needs RDF. **Why not (iii) Datalog as the user language:** architects know SQL and
increasingly Cypher. Datalog fits internal rule evaluation (`ascent`) behind the scenes.

**SQL.** Keep it out of the core crate. Create `beam-sql` (separate WASM bundle, loaded on first use) that exposes
`tables.rs` as SQL tables:
1. Spike **DataFusion** (`default-features = false`; a custom `TableProvider` that builds Arrow batches from `tables.rs` on
   scan, so no persistent copy). It has an upstream-tested wasm32 build, a strong optimizer, CTEs and window functions, and the
   same engine on the server.
2. Acceptance gate: measure the compressed WASM size. If it is too large (for example over ~6 MB brotli, Beam's choice),
   use **GlueSQL** with a custom read-only store, or **rusqlite + sqlite-wasm-rs** (copy tables into an in-memory DB per query
   session).
3. Then add `graph_table('MATCH … COLUMNS(…)')` as a table function backed by the core matcher. This gives SQL/PGQ-style
   graph queries in SQL, mirroring PostgreSQL 19 and Oracle, without a second graph engine.

---

## B. Is a graph database needed?

| Option | Licence | Status | Fit for ≤50k objects, 2–5 editors, self-hosted |
|---|---|---|---|
| In-memory `Model` + `GraphIndex` + own matcher + SQL crate | Beam (MIT) | n/a | **Best.** 50k objects are a few tens of MB in RAM. Traversals take µs–ms. One code path for browser and server |
| SQLite / Postgres as storage, graph computed in memory | public domain / PostgreSQL | PG 19 RC1 2026-10-15 with SQL/PGQ ([postgresql.org](https://www.postgresql.org/)) | **Right for the server's persistence** (commits, op log, snapshots, users). PG 19 SQL/PGQ can serve server-side reporting later without new infrastructure |
| Neo4j CE | GPLv3 ([Neo4j](https://neo4j.com/open-core-and-neo4j/)) | 2026.09.0 (per [Wikipedia](https://en.wikipedia.org/wiki/Neo4j), unverified) | Export/analytics target only |
| Memgraph | BSL ([README](https://github.com/memgraph/memgraph)) | v3.13.2, 2026-10-09 | Export target only |
| FalkorDB | SSPLv1 | active (a Rust rewrite is claimed, unverified) | Export target only. The licence is problematic to bundle |
| Apache AGE | Apache-2.0 | 1.7.0/1.8.0 (see A.3) | Possible if the server already runs Postgres, but PG 19 SQL/PGQ reduces the need |

**Recommendation B: no graph DB in the architecture.** The source of truth must be the Rust `Model`, because only it
enforces Archi's rules, cascades and lossless XML. Any database beside it is a derived copy with sync and consistency cost
and no performance benefit at this scale. On the server, persist to **Postgres** (multi-user) or **SQLite** (single-node or
self-hosted light): commit table, op log, snapshots as compressed blobs, and per-object history index. Offer a **"Export to
graph DB"** feature (Cypher `CREATE`/`MERGE` script or Neo4j bulk-import CSV) for users who want Neo4j Bloom, GDS and similar
tools. It is cheap to add and keeps Beam out of their licences.

---

## C. Versioned storage with branches and merge

| Project | What it is | Licence | Latest | WASM? | Maintained? | Fit for Beam |
|---|---|---|---|---|---|---|
| **coArchi2** | Archi's git collaboration plug-in, a complete rewrite | MIT ([GitHub](https://github.com/archimatetool/archi-modelrepository-plugin2)) | 1.3.4, 2026-06-15 ([Change Log](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Change-Log)); requires Archi ≥5.6; early access for Patreon supporters ([plug-ins page](https://www.archimatetool.com/plugins/)) | n/a (Java) | Yes, "work in progress" | **Defines the interop format.** See below |
| coArchi 1 | Grafico (one XML file per object) in git | MIT | 0.9.7 on the plug-ins page; the local clone was bumped to 0.9.8 on 2026-10-01 | n/a | "no longer maintained" per the [coArchi2 wiki](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Why-coArchi2) | Read-only bridge at most |
| TerminusDB | Git-for-data document/graph DB (Prolog + Rust) | Apache-2.0 | v12.0.8, 2026-10-12 ([releases](https://github.com/terminusdb/terminusdb/releases)); maintained by Gettier (formerly DFRNT) since 2025 ([Wikipedia](https://en.wikipedia.org/wiki/TerminusDB)) | No | Yes | Good concepts, but a separate server, a different data model, and no browser use |
| Dolt / DoltgreSQL | Git-versioned SQL DB (Go), cell-level merge | Apache-2.0 | **Doltgres 1.0, 2026-08-06** ([DoltHub](https://dolthub.com/blog/2026-08-06-doltgres-1-0/)) | No | Yes | Branch/merge/diff of `tables.rs` rows for free, but Go server-only, rows ≠ valid models, and lossless XML only as blobs |
| Loro | Rust CRDT with history DAG, checkout, fork, version vectors | MIT ([GitHub](https://github.com/loro-dev/loro)) | loro-crdt 1.16.4, 2026-09-30 ([releases](https://github.com/loro-dev/loro/releases)) | Yes | Yes | Merges never conflict, so ArchiMate validation and conflict review are lost. Needs a second representation (see `collaboration-concept.md` §2) |
| Automerge 3 | CRDT (Rust core, JS) | MIT | JS 3.5.0, 2026-09-16 ([releases](https://github.com/automerge/automerge/releases)); Rust 0.11.0, 2026-08 ([blog](https://automerge.org/blog/2026-august/)) | Yes | Yes | Same objection. Branching ("Patchwork") is still Ink & Switch research ([notebook](https://www.inkandswitch.com/patchwork/notebook/)); Keyhive (access control) is a prototype ([ARK guide](https://automerge.org/docs/keyhive/ark-api-guide/)) |
| Irmin | Git-like mergeable store (OCaml) | ISC | 3.11.0, 2025-06 (third-party listing, unverified) | via js_of_ocaml | Slow | Conceptual reference only (typed merge functions) |
| EMF Compare | Generic EMF model compare/merge, 2- and 3-way | EPL-2.0 | 3.3.25, 2024-06-06; state "Mature" ([Eclipse](https://projects.eclipse.org/projects/modeling.emfcompare)) | No | Low cadence | Reference algorithm (coArchi2 uses it) |
| Eclipse CDO | Model repository with branches and audits | EPL | 4.38 (2025-12 train) ([Marketplace](https://marketplace.eclipse.org/content/cdo-model-repository)) | No | Yes | Reference for "branch points + revision per object" |
| EMFStore | Operation-based model versioning | EPL | 1.10.0, 2018 ([Eclipse](https://projects.eclipse.org/projects/modeling.emfstore)) | No | Dormant | Reference for op-based merge (closest to Beam's op log) |
| Sparx EA | Package **baselines**, compare, merge baseline → model change by change ([EA 17 guide](https://sparxsystems.com/resources/user-guides/17.0/large-print/repository/change-management.pdf)) | commercial | EA 17 | — | — | Shows the "release = baseline per package" pattern |
| Ardoq Scenarios | Branch "any part" of the architecture, diff against mainline, merge wizard (metamodel then data, both directions) ([intro](https://help.ardoq.com/en/articles/44014-introducing-scenarios-model-alternative-futures-and-analyze-the-impact-of-change), [merge](https://help.ardoq.com/en/articles/44026-how-to-merge-your-scenarios-and-mainline-data)) | commercial | — | — | — | **Model for scoped branches.** Conflict details unverified |
| Bizzdesign, LeanIX | — | commercial | — | — | — | Branch/merge behaviour **unverified** (no public docs found) |

**coArchi2 facts that matter.** It stores the model as Archi's native single `model.archimate` at the repo root plus an
`images/` folder, with one model per repository
([Technical Considerations](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Technical-Considerations),
[Concepts](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Concepts)). It merges "at the semantic
level" with **EMF Compare**, appends an **XML manifest of changed object ids (added/modified) to each commit message**, and
supports branches and tags ([Branches](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Branches)).
Conflict handling is still "work in progress": when a merge fails, the user chooses **"Mine" or "Theirs"** for the whole
merge ([Refresh Model](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Refresh-Model)). Per-object history is
slow because whole versions must be loaded and compared
([Why coArchi2](https://github.com/archimatetool/archi-modelrepository-plugin2/wiki/Why-coArchi2)).

### Recommendation C

**Build versioning into Beam on the existing op-log design. Make it git-shaped and coArchi2-compatible.**

1. **Commit DAG.** `Commit { id (content hash), parents[], author, time, message, tree }`. Each **tree** is a map
   `object id → hash of the object's canonical serialization`, which works like a git tree or Dolt's prolly tree. Diffing two
   commits then costs O(changed objects). The **op log** between commits holds the fine-grained, invertible edits (and live
   collaboration). Store full **snapshots** (canonical `.archimate` XML, compressed) at tags and every N commits.
2. **Branch** = movable named pointer. **Release** = immutable tag plus metadata (name, date, status, notes, scope).
3. **Per-folder versioning = scoped branches.** A branch can declare a scope (folder subtrees and views). Edits outside
   the scope are blocked or flagged, and a merge back only applies scoped changes plus the relationships and diagram references
   they need. Do **not** version folders as independent repositories: ArchiMate relationships and views cross folders by
   design, so independently versioned folders produce dangling references at every merge. Ardoq Scenarios and EA package
   baselines both scope the *branch* or *baseline* and keep one repository.
4. **Three-way merge** in `archimate-core` (pure Rust), so the browser can preview a merge and the server can run the same
   code: base = merge-base commit, ours and theirs = tips. Section D has the conflict model.
5. **Per-object history** (goal 5) comes for free: index `object id → [(commit/tx, op, before, after, author)]` from the op
   log. Beam's ops already carry the before values (invertible). This is exactly what coArchi2 lacks.
6. **Interop.** Export or mirror any branch as a coArchi2-style git repo (`model.archimate` + `images/`, plus the manifest in
   the commit message; read its exact format from the coArchi2 source first). Use **gitoxide** on the server for this
   (pure-Rust git; not evaluated here). Beam's lossless writer makes a coArchi2 user and a Beam user able to share history.
   It also gives a "plain git backup" story for free.

Not recommended as the backbone: TerminusDB or Dolt (an extra server, a model in a foreign shape, and validation still
needed in Beam), CRDTs (no conflicts means no review; this is already argued in `collaboration-concept.md`), and EMF
tooling (Java). Use them as design references.

---

## D. Model diff, merge and import matching

| Building block | Licence | Latest | Use in Beam |
|---|---|---|---|
| `strsim` (Jaro-Winkler, Levenshtein, Sørensen-Dice) | MIT | 0.11.1, 2024-04-02 ([crates.io](https://crates.io/crates/strsim)); stable, rarely changes | Name similarity |
| `pathfinding` (`kuhn_munkres` Hungarian assignment) | MIT/Apache-2.0 | 4.16.0, 2026-09-07 ([crates.io](https://crates.io/crates/pathfinding)) | Optimal one-to-one matching per candidate block |
| `diffy` (diff + **three-way text merge**) | MIT OR Apache-2.0 | 0.5.2, 2026-08-31 ([crates.io](https://crates.io/crates/diffy)) | Merging multi-line documentation fields |
| Semantic model-merge crate in Rust | — | none found | Build in the core |
| EMF Compare (reference) | EPL | 3.3.25 | Phases match → diff → equivalence/requirements → conflicts. Matching by ID, with **proximity (edit-distance) fallback** for unmatched objects ([dev-doc commit](https://eclipse.googlesource.com/emfcompare/org.eclipse.emf.compare/+/c2fbb955e26d0ddacea7d13befd4e4377bc5722c%5E%21/)). Conflicts exist only in three-way comparisons and are split into **real** and **pseudo** (same change on both sides) ([developer guide](https://eclipse.dev/emfcompare/documentation/latest/developer/developer-guide.html)) |
| Archi Model Importer (reference, already in `knowledge/archi-internals/model-importer.md`) | MIT | Archi 5.10 | ID-only matching, profiles by type + case-insensitive name, class mismatch aborts, "update" overwrites |
| Research | — | — | Collaborative conflict resolution in model versioning (Brosch et al., AMOR, [ECSCW 2009](https://www.springerprofessional.de/en/we-can-work-it-out-collaborative-conflict-resolution-in-model-ve/1959562)); operation-based merging (EMFStore) |

The state of the art in EA tools is modest. Archi matches by id only. coArchi2 offers a whole-merge Mine/Theirs choice.
Sparx compares a baseline and merges one way, item by item. Ardoq uses a metamodel-then-data merge wizard. No tool I found
documents similarity-based matching with per-conflict review for ArchiMate. **This is a real differentiator for Beam.**

### Recommendation D: algorithm

**1. Matching (import, or merge of models with foreign ids)**
1. Exact id. If the id matches but the class differs, report a conflict. Do not abort the way Archi does (`ImportException`).
2. For the rest, generate candidates by **blocking** on concept type (and on specialization). Allow cross-type candidates
   only for known conversions (for example ArchiMate 3→4 merged behaviour types).
3. Score = weighted sum of: normalized name similarity (Jaro-Winkler on case- and whitespace-normalized names), property
   key/value Jaccard, documentation similarity, folder-path similarity and **neighbourhood agreement** (the share of
   relationships whose other end is already matched). Iterate 2–3 rounds so matches propagate, in the style of
   similarity flooding.
4. Per block, solve **one-to-one assignment** (`kuhn_munkres`). Above the high threshold, match automatically. Between the
   thresholds, mark it **ambiguous** and let the user confirm. Below the low threshold, treat it as new.
5. Relationships match by (type, matched source, matched target), with name as a tie-breaker. Views match by name plus
   overlap of referenced concepts. Profiles match by type + name (Archi rule).
6. Persist confirmed matches as an **id-mapping table per source**, so the next import is deterministic.

**2. Diff** per matched pair: attributes (name, documentation, typed attributes), properties (an *ordered list that can
contain duplicate keys* in Archi, so diff them as a list), folder membership and order, relationship endpoints, and view
content (diagram objects, bounds, nesting, connections, styles). Represent the result as Beam `Op`s, so applying a merge is
the existing undoable `Editor` path.

**3. Conflict taxonomy (three-way)**

| Kind | Example | Default |
|---|---|---|
| update/update (real) | name changed differently on both sides | user picks one; documentation can use a line-level `diffy` merge |
| update/update (pseudo) | same change on both sides | auto-resolve |
| delete/update | element deleted in ours, renamed in theirs | user |
| delete/use (dangling) | element deleted on one side; on the other side a new relationship, diagram reference or view reference to it | user. Never produce dangling references |
| move/move | folder moves or view re-nesting to different parents | user |
| add/add duplicate | both sides add the same-type, same-name element with different ids | suggest a merge, using the matcher |
| order | child order in folders or properties | auto (prefer ours), report as info |
| **validity after merge** | relationship now invalid (endpoint type changed), nested element breaks ARM, connection without its relationship, junction mixing types, folder cycle | re-run `Rules::check` and the validator on the merged model. Block or flag the merge |

The merge result is valid only after this final semantic validation pass. Textual or structural merging alone cannot
guarantee validity, which is coArchi2's known weak point.

**4. Imports as vendor branches.** For recurring imports (CSV from a CMDB, OEF from another tool), keep a hidden branch
per source holding the *last imported state*. A new import is committed there first and then merged three-way into the
target (base = previous import, theirs = new import, ours = current model). Only real conflicts surface, and local edits
are not overwritten every time. A first-time import is a two-way merge: everything is "new", "changed" or "only in target"
(keep by default).

---

## E. ArchiMate 4 and the Exchange Format

| Item | Status |
|---|---|
| ArchiMate 4 Specification | **C260, adopted, published 27 April 2026, supersedes C226 (3.2)** ([Open Group publications](https://publications.opengroup.org/c260), [announcement](https://www.opengroup.org/The-Open-Group-Announces-ArchiMate%C2%AE-4-Specification)) |
| Key changes | 60 → 42 concepts; layers become domains; behaviour (process, function and similar) merged into a Common Domain; Interaction, Representation, Contract, Constraint and Gap deprecated; relationship multiplicities ([Bizzdesign, 2026-08-20](https://bizzdesign.com/blog/archimate-4-changes), vendor source) |
| Exchange format for ArchiMate 4 | **Not found.** The Open Group XSD page lists only the 3.1 schemas (updated 2019-11-15) ([opengroup.org/xsd/archimate](https://www.opengroup.org/xsd/archimate/)). Absence is unverified |
| Archi | 5.10 released 2026-09-03 ([Archi blog](https://www.archimatetool.com/blog/)); no ArchiMate 4 announcement. The `release_5.10.0` source only uses the `xsd/archimate/3.0/` and `3.1/` namespaces (checked locally) |
| Other tools | Visual Paradigm and Lucid announce ArchiMate 4 support (search results only, unverified) |

**Implications for storage.** Keep commits, trees, diffs and ops **metamodel-agnostic**. Objects are identified by id, with
type as the `xsi:type` string and attributes as generic fields, so a 3.x→4 conversion becomes an ordinary commit
("Convert to ArchiMate 4") built from ops, and merges across that commit still work. Store new ArchiMate 4 features
(multiplicities) in `extra_attrs` until Archi defines its serialization. When an ArchiMate 4 OEF schema appears, it is just
another importer and exporter in front of the same matching and merge pipeline from section D.

---

## Unverified items to check before decisions

- The Kùzu/Apple acquisition (forum statement only). The DuckPGQ-in-DuckDB-WASM combination. WASM binary sizes of
  DataFusion and GlueSQL (measure in the spike). Whether `sqlite-wasm-rs` builds on the GNU/Windows toolchain without clang.
- The coArchi2 commit-manifest format and merge internals: read the plug-in source before building the bridge.
- Bizzdesign, LeanIX and Ardoq conflict-resolution details. The Neo4j 2026.09 version. FalkorDB's Rust rewrite.
- Whether an ArchiMate 4 exchange-format schema or snapshot exists in the Open Group catalogue.
