# E3 · Files, import and export

**Goal:** Beam reads and writes everything Archi does, byte-identical where Archi writes the
format, and adds what Archi lacks: configurable tables, Excel, reports, and an import that shows
what it is going to change.

**Rule (non-negotiable):** the `.archimate` file stays exactly Archi's format; the Open Exchange
Format and Archi's CSV stay byte-identical to Archi's output. Everything Beam keeps besides that
carries a `beamFormat` (`docs/DECISIONS.md`).

## Open

### 61 · Import with conflict review · F · P2 · [ ]
- **Why:** importing a model, CSV or Open Exchange file into an existing model today applies Archi's
  rules in one step (update by id, add the rest). With several sources (other teams, CMDB exports,
  Excel lists) people need to see what will change and decide per object before it happens.
- **Acceptance:**
  - Every import first produces a **change set** (added, changed with before/after per field,
    deleted where the format says so) shown as a preview; nothing changes until "Apply".
  - Matching: by id first (Archi's rule); optionally by type + name (exact, then similar names),
    and by a chosen property as an external key (e.g. a CMDB id). Each match shows why it matched.
  - Conflicts are listed by kind: same field changed differently, object deleted here but changed
    there, a relationship that would break Archi's rules, a reference that would dangle, two
    imported objects matching one existing object.
  - Accept or reject per object, per field, or per kind; the result is one undo step whose
    history (24) says which import made each change.
  - Archi's default behaviour stays available and gives exactly Archi's result (oracle tests in
    `exchange_merge.rs`, `exchange_csv_import.rs` keep passing).
- **Depends on:** 49 (diff and patch), 60 (merge engine and conflict UI, shared with branches).

### 62 · Bug: a ZIP-format model cannot be merged into the open one · Bug · P2 · [ ]
- "Model into this Model (merge)" reads the file as text (`exchange.ts`), so an `.archimate` saved as
  an archive (with images) fails. Read it with `fromBytes` like Open does, and merge its images.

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

### 155 · Large imports are slow · NF · P2 · [ ]
- Measured while building 144 (2026-12-23): the importer's time grows with the square of the size. 4,000 elements and 4,000 relationships take about 1 s into an empty model and 3 s into one of the same size; 40,000 of each did not finish in 10 minutes.
- **Acceptance:** 50,000 elements and 50,000 relationships import in under 10 s (CSV and model merge) with the same results (`exchange_csv_import.rs`, the merge oracle tests); a line in the scale benchmark.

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
