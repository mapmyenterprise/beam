# E3 · Files, import and export

**Goal:** Beam reads and writes everything Archi does, byte-identical where Archi writes the
format, and adds what Archi lacks: configurable tables, Excel, reports, and an import that shows
what it is going to change.

**Rule (non-negotiable):** the `.archimate` file stays exactly Archi's format; the Open Exchange
Format and Archi's CSV stay byte-identical to Archi's output. Everything Beam keeps besides that
carries a `beamFormat` (`docs/DECISIONS.md`).

## Open

### 63 · Save back to the opened file · F · P2 · [x]
- **Done** (2026-12-25, branch `save-file`): `model-file.ts` (pickers, compare, write), `save-model.ts` (what is asked), the file is kept with
  the working copy. `e2e/save-file.spec.ts`; decisions in `docs/DECISIONS.md`. **To check by hand in Chrome and Edge**, because no test can
  answer the browser's own dialogs: open, change, save, look at the file; refuse the permission; save after a reload.
- Before:
- Save writes a download today and marks the model saved without knowing whether the user kept it.
  Where the browser allows it (File System Access API, Chromium), Save writes back to the opened
  file and Save As asks for a new one; elsewhere keep the download.
- Also the short way to Git (195): with a file in a cloned repository, Save changes that file, and any Git program commits it. P2 since
  2026-12-25 for that reason.

### 213 · Write texts with the same characters as Archi · NF · P3 · [ ]
- **Why:** found with 63: in a text, Archi writes `>` as it is and `"` as `&quot;`; Beam does it the other way round. Both mean the same, but
  the first save in Beam changes such lines, and Git shows them.
- **Acceptance:** a file from Archi that is opened and saved without a change is the same, byte for byte, line ends aside; checked with
  all fixtures. Where attributes or their order differ, it is written down why.

### 196 · Leave nothing behind in this browser · F · P2 · [ ]
- **Why:** **Clear List…** under Recent keeps the copy of the open model, and releases stay too. On a shared computer only clearing the browser's
  data removes everything (found while writing "where your data is", 2026-12-25).
- **Acceptance:** one command closes the model and removes every model and release kept in this browser, after a question that names what
  is not saved; other tabs with a model are named, not emptied.

### 195 · Work on a model in a Git repository from the browser · F · P2 · [ ]
- **Why:** asked by the user on 2026-12-25. Beam alone in the browser can share a model only as a file that somebody commits by hand; people
  who have a repository and no server want to open, change and save it there.
- **Already there:** any Git program works with the file (with 63 without a download); `beam merge3` merges two versions as Git's merge
  driver (60).
- **Acceptance (first idea):** open a model from a repository and branch; save makes a commit with a message; if somebody else was
  faster, Beam says so and merges (177) instead of overwriting; nothing goes anywhere before the user connects a repository.
- **To decide first:** a browser cannot speak Git's own protocol to GitHub or GitLab (they do not allow it from other sites), but their REST
  APIs can be used from a page. That needs a token of the user in the browser, and the Content Security Policy (75), which forbids every
  other server today, opened for the hosts chosen. The other way is the Beam server as the one that talks to Git (22, the coArchi2
  bridge), where no token is in the browser. Archives with images are binary to Git; coArchi2's layout (`model.archimate` and
  `images/`) is not.
- **Depends on:** 63, 177; related: 22, 57.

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

### 166 · Lost ids that references still name · F · P3 · [ ]
- **Why:** found in 159. When the id of an element or relationship was overwritten or taken out, the object gets a new one, but
  relationships and figures still name the old one. Beam lists the relationships under "Problems"; real Archi refuses
  the file ("Unresolved reference"), also after Beam has saved it. For figures Beam finds the lost id again (their connections name it).
- **Acceptance:** where exactly one object can be the one that is meant, it gets the old id back; other references to nothing are
  told when the file is opened, and can be deleted or led to an object, so that Archi opens what Beam saves.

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
| 61, 61.2 | Import with a review, the UI (2026-12-24): a dialog with the changes of the list that Compare has, checkboxes for objects, fields, folders and kinds, matching options, suggestions, conflicts in words, what is left out because of a decision; "Import as Archi Does"; planned again when the model changed. Same field changed on both sides and deleted here but changed there: the core tells them if it knows the version the file was made from; finding that version, and three-way merging, are story 60 | `import-review.spec.ts` (also with the real server), `unit/import-decisions.test.mjs`, `exchange.spec.ts` |
| 159 | Bug: a damaged file with an id twice or missing could stop editing (2026-12-24). Such ids are repaired where a model is read or an editor is made, and listed to the user (web, `beam`, MCP, upload answer); what Archi does with them is in `file-format.md` §5a. Undo of a reconnect from an end that does not exist is fixed, too | `tests/ids.rs` (random damage with edits, undo, diff, working copy, script runs, imports; a server's log), `repaired-ids.spec.ts`, `cli.rs`, `mcp.rs`, `beam-server/tests/server.rs`; `tests/probe-duplicate-ids.ajs` |
| 62 | Bug: a ZIP-format model could not be merged into the open one. Images come in with what shows them, under the paths Archi gives them, also in shared models | `exchange_merge.rs` against real Archi (`tests/build-fixture-merge-images.ajs`), `import_review.rs`, `exchange.spec.ts` |
| 155 | Large imports are fast (2026-12-24): the importer finds objects by id instead of searching the model for each one. 50,000 elements and 50,000 relationships: model merge 0.7 s, with the change to the open model 2 s, CSV 1 s (before: over 10 minutes) | `examples/scale.rs`; the same results as before in the oracle tests and against the old importer on 2,160 random imports |
