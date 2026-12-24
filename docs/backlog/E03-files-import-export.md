# E3 · Files, import and export

**Goal:** Beam reads and writes everything Archi does, byte-identical where Archi writes the
format, and adds what Archi lacks: configurable tables, Excel, reports, and an import that shows
what it is going to change.

**Rule (non-negotiable):** the `.archimate` file stays exactly Archi's format; the Open Exchange
Format and Archi's CSV stay byte-identical to Archi's output. Everything Beam keeps besides that
carries a `beamFormat` (`docs/DECISIONS.md`).

## Open

### 61 · Import with conflict review · F · P2 · [~]
- **Why:** importing a model, CSV or Open Exchange file into an existing model today applies Archi's
  rules in one step (update by id, add the rest). With several sources (other teams, CMDB exports,
  Excel lists) people need to see what will change and decide per object before it happens.
- **Steps:** **61.1** the core and its WASM API: done (see "Done"). **61.2** the review in the UI: open.
- **Acceptance of 61.2:**
  - "CSV into this Model…", "Model into this Model (merge)…" and a new entry for Open Exchange files
    show the plan first: added, changed with before/after per field, removed from views; nothing
    changes until "Apply". The panel of Compare (59) shows the same types.
  - The matching options (by type and name, similar names, a property as key) can be set; each match
    shows why it matched; a suggestion is confirmed or not by a click, which plans again.
  - The conflicts are listed by kind, each with what the import does about it.
  - Accept or reject per object, per field and per kind; what is left out because of it is shown
    before "Apply" (`checkImport`). The error `outdated` plans again and keeps the decisions.
  - "Import as Archi does" stays one click away.
  - The labels in the history ("Import CSV: rows.csv") are translated up to the colon.
- **Restriction:** "same field changed differently" and "deleted here but changed there" need the state
  both sides started from. The core tells them if the caller knows the version of the open model the
  file was made from (as far back as the log reaches). Finding that version, and a real three-way
  merge, are story 60.

### 63 · Save back to the opened file · F · P3 · [ ]
- Save writes a download today and marks the model saved without knowing whether the user kept it.
  Where the browser allows it (File System Access API, Chromium), Save writes back to the opened
  file and Save As asks for a new one; elsewhere keep the download.

### 33 · Report export: HTML and Markdown · F · P3 · [ ]
- HTML report like Archi's (model tree, views as images, element pages) and a Markdown export (one
  file per view/element or one document), views attached as PNG/SVG, documentation rendered from
  Markdown; optionally each view also as Mermaid text. Mermaid can express the structure (elements
  as nodes with ArchiMate colours and labels, relationships as typed edges, nesting as subgraphs)
  but not Archi's layout or exact notation, so PNG/SVG stays the faithful picture and Mermaid the
  diffable text version. Requested 2026-10-14.
- **21** (HTML report like Archi) is part of this story.

### 134 · Open Exchange export: Dublin Core metadata · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `org.opengroup.archimate.xmlexchange/wizard/ExportToXMLPageMetadata` and `XMLModelExporter.writeMetadata`: 15 `dc` fields in a fixed order, with the namespace only when a field is set.
- **Acceptance:** The fields are in the export dialog; Output byte-identical to Archi's (`exchange_oef.rs`); Archi imports it (probe).

### 135 · Document report like Archi's Jasper report (DOCX/PDF) · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `com.archimatetool.jasperreports/JasperReportsExporter` writes the Customizable Report as HTML, PDF, DOCX, PPT, RTF or ODT. Story 33 covers only HTML and Markdown; this could be folded into it.
- **Acceptance:** DOCX and PDF with the report's chapters: model; views as images; elements per layer with documentation and properties; relationships; A title option; A snapshot test of the structure.

### 156 · Bug: an import loses sketches and canvases, and leaves references to them · Bug · P3 · [ ]
- Archi's Model Importer brings in every kind of view. Beam's passes over sketches and canvases without a
  word, and a view reference to one then refers to nothing (found with 61.1; `view-references.archimate`).
  The import with a review says so (`notSupported`) and leaves the references out.
- **Acceptance:** sketches and canvases are merged as they are in the file, with their images, by id as
  other views; an oracle fixture; references to them stay.

### 157 · Saving a view with very many connections at one figure is slow · NF · P3 · [ ]
- Writing the file compares every connection at a figure with every other (`target_list` and `nested` in
  `io.rs`): 20,000 connections at one figure take many seconds. No real model has that, a crafted file can.
- **Acceptance:** the time grows with the number of connections; the files stay byte-identical.

## Done

| # | Story | Proof |
|---|---|---|
| 3 | CSV export in Archi's format (`elements.csv`, `relations.csv`, `properties.csv`) | `exchange_csv.rs` (4 cases byte-identical to Archi's CLI export), UI download byte-identical (`exchange.spec.ts`) |
| 4 | CSV import (new model and into an existing model, Archi's update rules) | `exchange_csv_import.rs` (into model, new model, Archi's errors) |
| 5 | Open Exchange Format export | `exchange_oef.rs` (8 exports byte-identical), `exchange.spec.ts`; no XSD validation beyond the root |
| 6 | Open Exchange Format import | `exchange_oef.rs` (8 imports match Archi), `exchange.spec.ts` |
| 7 | Import another model into the open one (Archi's Model Importer) | `exchange_merge.rs` (default, update, updateAll, unrelated model) |
| 8 | Import / export in the UI: file menu, context menu, download/upload, errors shown | `exchange.spec.ts` |
| 18 | Export a view as PNG / JPEG / SVG / PDF, same size as Archi's export | `export.spec.ts` |
| 41 | Table export, configurable: Archi's CSV plus Beam's tables (views, view objects, view connections, folders, extra columns), as CSV files, one ZIP, into a folder, or Excel; whole model or a part; export profiles in Settings (`beamFormat` 1) | `tables.rs`, `tests/tables.rs`, `exchange_csv.rs` still byte-identical, `table-export.spec.ts` |
| – | Archi's archive format (models with images): open and save | `archive.rs`, `tests/archive.rs` (c5785d5) |
| – | Model templates (`.architemplate`): New Model from Template, Save As Template | see 35 in E6 |
| 153 | Bug: a CSV file with missing columns stops editing (found while measuring story 54): the core read columns the header did not have. Now "Incorrect Header in Elements file" / "… Relations file"; only the Specialization is optional | `exchange_csv_import.rs` |
| 61.1 | Import with a review, core and WASM API (2026-12-24): a plan of every import (model as XML or archive, Open Exchange, CSV) as a comparison, with matches and their reasons, suggestions, and conflicts by kind; decisions per object, field and kind; applied as one step, also in shared models. `import_review.rs` | `tests/import_review.rs`, `tests/import_review_random.rs` (random models, decisions and mangled files), `web/unit/import-review.test.mjs`; everything accepted is Archi's import for all fixtures |
| 62 | Bug: a ZIP-format model could not be merged into the open one. Images come in with what shows them, under the paths Archi gives them, also in shared models | `exchange_merge.rs` against real Archi (`tests/build-fixture-merge-images.ajs`), `import_review.rs`, `exchange.spec.ts` |
| 155 | Large imports are fast (2026-12-24): the importer finds objects by id instead of searching the model for each one. 50,000 elements and 50,000 relationships: model merge 0.7 s, with the change to the open model 2 s, CSV 1 s (before: over 10 minutes) | `examples/scale.rs`; the same results as before in the oracle tests and against the old importer on 2,160 random imports |
