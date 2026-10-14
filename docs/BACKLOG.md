# Beam backlog

Worked top to bottom. Each item is done when it is implemented, tested (Rust and/or Playwright) and,
where Archi has the same feature, checked against real Archi (oracle). Status: `[ ]` open,
`[~]` in progress, `[x]` done (with the commit or test that proves it).

## Now

| # | Feature | Acceptance / test | Oracle | Status |
|---|---|---|---|---|
| 1 | Resizable side panels (model tree, palette), sizes remembered | Playwright: drag the splitter, width changes, survives reload | – | [x] `workbench.spec.ts` |
| 2 | Context menu everywhere in the app: right-click anywhere shows the main functions (open, import, export, save, undo/redo, search, new view…) plus what fits the spot | Playwright: right-click on header, tree, palette, inspector, canvas | – | [x] `workbench.spec.ts` (text fields keep the browser menu for copy/paste) |
| 3 | CSV export (Archi format: `elements.csv`, `relations.csv`, `properties.csv`) | Rust: byte-compare with Archi's export of the same model | Archi CLI `--csv.export` | [x] `exchange_csv.rs` (4 cases byte-identical), UI download byte-identical (`exchange.spec.ts`) |
| 4 | CSV import (new model and into an existing model, Archi's update rules) | Rust: import Archi's CSV, compare model with Archi's import result | Archi CLI `--csv.import` | [x] `exchange_csv_import.rs` (into model, new model, Archi's errors) |
| 5 | Open Exchange Format export (`.xml`, ArchiMate 3.1 exchange) | Rust: compare with Archi's export; XML validates against the Open Group XSD | Archi CLI `--xmlexchange.export` | [x] `exchange_oef.rs` (8 exports byte-identical), UI download byte-identical (`exchange.spec.ts`); no XSD validation beyond the root |
| 6 | Open Exchange Format import | Rust: import Archi's export, compare with Archi's import of the same file | Archi CLI `--xmlexchange.import` | [x] `exchange_oef.rs` (8 imports match Archi), UI import (`exchange.spec.ts`) |
| 7 | Import another model into the open one (merge, Archi's Model Importer: update by id, add new) | Rust: compare with Archi's import result | Archi CLI model importer | [x] `exchange_merge.rs` (default, update, updateAll, unrelated model) |
| 8 | Import / export in the UI: file menu + context menu, download/upload, errors shown | Playwright: each format round trip through the UI | – | [x] `exchange.spec.ts`: CSV, Open Exchange, merge, new model, errors |
| 9 | jArchi scripts in Beam: run `.ajs` scripts in the browser against the open model (jArchi API subset: `$()`, `model`, `console`, `.prop()`, create/delete elements, relationships, views) | Same script in real Archi and in Beam gives the same model | jArchi headless | [x] `scripts.spec.ts`: 7 oracle scripts (select, create, props, delete, errors, style, load-exit) give the same output and saved model as real Archi; priority B (notes/groups, specializations, re-pointing ends, fonts, bendpoints) open |
| 10 | Script console UI: open/paste a script, run, see console output, undo the whole run as one step | Playwright | – | [x] `scripts.spec.ts` |

## Next

| # | Feature | Notes |
|---|---|---|
| 11 | Create views, folders, notes, groups; delete views; move items between folders | Archi commands in `knowledge/archi-internals/commands-and-editing.md` | [x] `structure_oracle.rs` (same model as real Archi), `structure.spec.ts` |
| 12 | Reconnect a connection end (with propagation to other views) | `ReconnectDiagramConnectionCommand` | [x] `reconnect_oracle.rs` (same file as real Archi, list order included), `reconnect.spec.ts`; jArchi `rel.source/target = x` |
| 13 | Copy / paste (within and between views) | Archi `CopySnapshot` | [x] `clipboard.rs`, `clipboard.spec.ts` (rules from Archi's source; no headless oracle for pasting) |
| 14 | Specializations (profiles) and images | file-format.md |
| 15 | Viewpoints (restrict palette and ghost elements) | | [~] core + oracle done (`viewpoints_oracle.rs`), UI open — see `docs/HANDOFF.md` |
| 16 | Zoom, pan, fit; grid and snap | |
| 17 | Align / match size / arrange | |
| 18 | Export view as PNG / JPEG / SVG / PDF | [x] `export.spec.ts`: same size as Archi's export (whole view + 10 px margin, scale 25–400 %), images embedded, vector SVG and PDF |
| 19 | Online collaboration, phases P0–P8 | `docs/collaboration-concept.md` (open questions first) |
| 20 | Model validation (Archi's Validator: unused elements, empty views, …) | `com.archimatetool.hammer` |
| 21 | Reports (HTML report like Archi) | |
| 22 | coArchi bridge | collaboration concept, later phase |
| 23 | Graph queries with an established query language (openCypher / ISO GQL pattern syntax) over the model: query panel, results as table, select/highlight on views, use in scripts | Decided 2026-10-14: later, but **before** online collaboration (item 19); language to be chosen then (recommendation: openCypher/GQL pattern syntax in the core, optional Neo4j export) |
| 24 | Change history per object (element, relationship, view, folder): who changed what, when, before/after; stored as JSON next to the model (Archi file stays untouched), later distributed; basis for conflict resolution in collaboration | Requested 2026-10-14. Builds on collaboration P0 (commands as data): every undo step already is a list of invertible ops. See `docs/collaboration-concept.md` §9 |
| 25 | ArchiMate 4 (The Open Group C260, April 2026) alongside 3.2: 42 instead of ~60 element types (common behaviour domain, no layer-specific Process/Function/Event/Service/Interaction, Constraint/Contract/Gap/Representation become specializations), domains instead of layers, relationship multiplicity, changed validity rules; migration 3.2 → 4 as previewed transformations | Requested 2026-10-14. Archi 5.10 (our oracle) supports 3.2 only, so no oracle yet: rules come from the spec's own tables (C260 appendices), file format waits for Archi's or is a Beam extension. Decide after reading C260 |
| 25a | ArchiMate 4 preparation (decided 2026-10-14: plan for it, build later) | **Language switch** per model (3.2 / 4): in 4 mode the palette hides the 3.2-only elements (layer-specific behaviour, Interaction, Constraint, Contract, Gap, Representation, Implementation Event). **Conformance template**: highlight elements and relationships on views and in the tree that are not ArchiMate 4 conform, with a tip for each ("Business Process → Process", "Contract → Business Object with specialization 'Contract'"). **Migration help**: the tips as previewed transformations (Property Workbench style), one undo step. Preparation now: keep the element catalog, relationship rules and notation keyed by language version instead of hard-coded 3.2, so a 4.0 table can be added next to them |
| 26 | Element hints: a short description of every element and relationship type and how to use it (Archi's "Hints" view), shown as a tooltip on palette entries and in a hint panel for the selected object | Requested 2026-10-14. Archi's 110 hint texts (sources/archi/com.archimatetool.help/hints/*.html) are MIT-licensed (© Phillip Beauvoir, Jean-Baptiste Sarrodie, The Open Group): reuse with attribution, later add ArchiMate 4 notes  [x] palette tooltips, Hints tab (`workbench.spec.ts`) |
| 27 | Analysis / Navigator, stronger than Archi's: start from an object and see neighbours by depth (N1, N2, N3…), direction (incoming/outgoing/both), relationship and element types to include or exclude, results as tree, table and highlighted on views/graph. Built on the query language (item 23): the clicks (depth, filters, "must not contain") generate the query, which stays visible and editable | Requested 2026-10-14. Archi's Navigator view (`editor/views/navigator`) and Model Relations are the baseline; merges with item 23 into one "Analysis" area |
| 28 | SQL over a relational view of the model: tables elements, relations, properties (the same three as Archi's CSV export, which Beam already writes byte-identically), plus views/view_objects/folders; SQL editor with results as table, saved queries, reports built on them (table, chart, export CSV/XLSX) | Requested 2026-10-14 (the user already works this way with Archi's CSV). In-browser engine, e.g. SQLite (sql.js) or DuckDB-WASM, loaded on demand. **Consider while building items 23/27:** one shared "relational view" of the model in the core, so SQL, the graph query language, the Property Workbench and reports read the same tables |
| 29 | Internationalisation: all UI texts from language files (English source, German first translation), language picker, guide for contributors adding a language | Decided 2026-10-14 (`docs/DECISIONS.md`) |
| 30 | Open-source readiness: translate the remaining German parts of `knowledge/` to English, CONTRIBUTING.md (how to build, test, use the Archi oracle), issue templates, public repo | Decided 2026-10-14 |
| 31 | Label expressions (Archi's `${name}`, `${property:key}`, `${documentation}`… on figures and connections, `textrender`): render them like Archi, edit them in the inspector, and show the computed labels in the model tree, search and the analysis area (item 27) | Requested 2026-10-14. Oracle: Archi renders labels (jArchi `labelExpression`/`labelValue`) |
| 32 | Markdown in documentation (elements, relationships, views, folders, model): edit with preview, render in the inspector, hints and exports; stored as plain text in the Archi file (Archi shows the raw text) | Requested 2026-10-14 |
| 33 | Report export: HTML report like Archi's (model tree, views as images, element pages) and a Markdown export (one file per view/element or one document), views attached as PNG/SVG, documentation rendered from Markdown; optionally each view also as Mermaid text | Requested 2026-10-14. Mermaid can express the structure (elements as nodes with ArchiMate colours/labels, relationships as typed edges, nesting/groups as subgraphs) but not Archi's layout or exact notation (Mermaid lays out itself; several ArchiMate arrowheads have no flowchart equivalent) — so PNG/SVG stays the faithful picture, Mermaid the diffable text version |

## Done

| Feature | Proof |
|---|---|
| Inspector: name, documentation, properties, purpose, relations, views; appearance | `crates/archimate-core/tests/properties_oracle.rs`, `web/e2e/workbench.spec.ts` (e72dc0f) |
| Palette with icons (click / drag) | `workbench.spec.ts` |
| Search & filter (name, documentation, properties, type, property key) | `workbench.spec.ts`, `properties_oracle.rs::search_and_inspect` |
| Context menus on view, figures, connections, bendpoints, tree | `workbench.spec.ts` |
| Live connections while dragging; bendpoint editing | `workbench.spec.ts`, `properties_oracle.rs::bendpoints_land_where_they_are_dropped` |
