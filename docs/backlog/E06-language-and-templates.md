# E6 · Modelling language, specializations and templates

**Goal:** ArchiMate 3.2 as Archi has it, ArchiMate 4 next to it, specializations and properties
managed better than in Archi, corporate identity through templates, EDGY as an Archi-compatible
add-on.

## Open

### 14 · Specializations (profiles) and images: editing · F · P2 · [~]
- Done: specializations and their images are read, shown on figures and in the tree, kept
  losslessly and copied with paste (171e0cd, `clipboard.rs`).
- Open: assign a specialization in the inspector; Archi's Specializations Manager (create, rename,
  delete, image); image library. The richer management is 14b.
- **Parity audit 2026-12-22** (`docs/architecture/parity-audit-2026-12-22.md`): assigning a specialization in the inspector is in scope; the palette group is story 113.

### 14b · Property Workbench · F · P2 · [?]
- Model-wide property matrix with column statistics and transformations, specializations with
  property schemas, insights; every change previewed (decided 2026-10-14 to go beyond Archi).
- **Waiting for the user:** feedback on the clickable prototype
  https://claude.ai/artifact/AMdjxC7Lk5hThxYurenFYZ.

### 25 · ArchiMate 4 alongside 3.2 · F · P3 · [ ]
- ArchiMate 4 (The Open Group C260, published 2026-04-27, supersedes 3.2): 42 instead of ~60
  element types (common behaviour domain; Interaction, Representation, Contract, Constraint, Gap
  deprecated), domains instead of layers, relationship multiplicity, changed validity rules;
  migration 3.2 → 4 as previewed transformations.
- No oracle yet: Archi 5.10 supports 3.2 only, and no ArchiMate 4 exchange schema is published
  (checked 2026-10-16). Rules come from the specification's tables; the file format waits for
  Archi's or is a Beam extension (`extra_attrs`). Decide after reading C260.

### 25a · ArchiMate 4 preparation · NF · P3 · [ ]
- Language switch per model (3.2 / 4); conformance highlighting with a tip per object; migration
  help as previewed transformations, one undo step.
- Preparation now: keep the element catalog, relationship rules and notation keyed by language
  version instead of hard-coded 3.2. Keep storage, diff and merge (E9) metamodel-agnostic, so a
  conversion to 4 is an ordinary commit.

### 32 · Markdown in documentation · F · P3 · [ ]
- Edit with preview, render in the inspector, hints and exports, for elements, relationships, views,
  folders and the model; stored as plain text in the Archi file (Archi shows the raw text).
  Requested 2026-10-14. Markdown → text for labels is already ported (`markdown.rs`).

### 35 · Templates and corporate identity, the colour-scheme part · F · P2 · [?]
- Done (Archi part): New Model from Template (including Archi's own), Save As Template with
  thumbnails, new ids like Archi (`template.rs`, `tests/template.rs`, `templates.spec.ts`,
  `knowledge/archi-internals/templates.md`).
- Open: a scheme (fill/line/font colours per element type, fonts, default sizes and figure type,
  specializations with images, property keys, folder structure, starter views), written into the
  model as explicit figure attributes so Archi shows it too; an extra template entry with
  `beamFormat`; apply a scheme to a model or view.
- **Waiting for the user:** the design (how the scheme is stored and applied).

### 37 · EDGY as Archi-compatible specializations · F · P3 · [?]
- EDGY elements as specializations of ArchiMate elements with EDGY icons, following the official
  mapping (https://enterprise.design/wiki/EDGY:ArchiMate), shipped as a template (35); palette
  section; EDGY colours as the template's scheme; later possibly an EDGY notation mode.
- **Waiting for the user:** EDGY's licence for icons and texts must allow bundling.

### 113 · Specializations in the palette · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ArchimateDiagramEditorPalette.createSpecializationsGroup` adds one entry per specialization, with its image (`SHOW_SPECIALIZATIONS_IN_PALETTE`, default on). Story 14 does not cover the palette.
- **Acceptance:** The group appears when the model has specializations; An entry creates the concept with the profile set. A relationship entry acts as a connection tool; Oracle: same XML as jArchi `createElement` + `specialization`; Depends on 14.

### 115 · Properties Manager: rename or delete a property key in the whole model · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Tools ▸ Properties Manager (`ED/actions/ShowPropertiesManagerHandler`, `ED/propertysections/UserPropertiesManagerDialog`) lists keys with usage counts and renames or deletes them everywhere, in one command. 14b is broader and waits for the user.
- **Acceptance:** Applies to concepts, views, folders, the model and figures, in one undo step; Oracle: the same file as real Archi after the same rename done by a jArchi script.

### 132 · ArchiMate Relationships table · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Help ▸ ArchiMate Relationships (`ArchiActionBarAdvisor.fActionShowRelationsMatrix` → `RelationshipsMatrixDialog`).
- **Acceptance:** A filterable element × element grid from `rules.rs`; A unit test checks every cell against `relationships.xml`.

### 133 · Template gallery: built-in templates and "My Templates" · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `templates/wizard/NewModelFromTemplateWizardPage`, `dialog/TemplateManagerDialog`, `SaveModelAsTemplateToCollectionWizardPage`. Beam asks for a file every time.
- **Acceptance:** A gallery of Archi's bundled template plus templates kept in the browser, with categories; Save As Template can add to it; `tests/template.rs` unchanged.

## Done

| # | Story | Proof |
|---|---|---|
| 15 | Viewpoints: restrict the palette, ghost elements, grey the tree; jArchi `view.viewpoint` | `viewpoints_oracle.rs` (Archi's list, all 1872 cells, ghosting as Archi rendered it), `viewpoints.spec.ts`, oracle `tests/jarchi-oracle/viewpoint.ajs` |
| 31 | Label expressions (Archi's `${name}`, `${property:key}`, … all ten renderers) on figures, connections and the tree; inspector field; jArchi `labelExpression`/`labelValue` | `labels.rs`, `tests/labels.rs`, `labels.spec.ts`; real Archi renders 161 expressions, Beam matches all (`labels_oracle`) |
