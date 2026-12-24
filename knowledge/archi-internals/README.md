# Archi internals: a knowledge base for porting Archi to Rust/WASM

This is a source-cited study of **Archi 5.10.0** (`sources/archi`, tag `release_5.10.0`),
**jArchi 1.12.0** (`sources/jarchi`), coArchi (`sources/coarchi`) and GEF Classic/Draw2d (`sources/gef`, tag `R_3_29`). The goal is a web ArchiMate
modeller: a Rust core compiled to WASM, a Vite+TS UI and an SVG canvas, with real Archi + jArchi
(headless) as the **test oracle**.
All paths in these files are relative to `sources/`. Where the source was unclear, the files say so.
Facts marked *verified* were confirmed by running the real Archi through `tools/run-jarchi.ps1`.

## Index

| File | Contents |
|---|---|
| [metamodel.md](metamodel.md) | EMF metamodel: class hierarchy, attributes, defaults, folders, profiles, IDs, **Rust type layout proposal** |
| [file-format.md](file-format.md) | `.archimate` XML and zip format, namespaces, `xsi:type` names, serialization rules, compatibility handlers, minimal example, Open Group exchange format |
| [relationship-rules.md](relationship-rules.md) | `relationships.xml` matrix, `isValidRelationship` incl. Junction rules, where checks are enforced, how to embed the rules in Rust |
| [diagram-model.md](diagram-model.md) | Views, nesting, relative bounds, default sizes, connections, **bendpoint math**, routing, z-order, ARM |
| [rendering.md](rendering.md) | Figures, default colours and sizes, alternate figures, icons, fonts, text layout, connection decorations |
| [commands-and-editing.md](commands-and-editing.md) | GEF command stack, create/move/delete with referential cleanup, undo/redo, **Rust command design** |
| [jarchi-bridge.md](jarchi-bridge.md) | How jArchi's JS API maps to EMF, the CLI, and **what oracle scripts actually exercise** |
| [csv-format.md](csv-format.md) | CSV export (3 files, quoting, BOM, sort order, special properties) and import (delimiter sniffing, ID matching, validation messages) |
| [open-exchange-format.md](open-exchange-format.md) | Open Group exchange XML: byte-level JDOM output, type and viewpoint mapping, property definitions, organizations, views and styles, import rules and losses |
| [model-importer.md](model-importer.md) | "Import Model" merge: ID and profile matching, update/updateAll, folder placement, view replacement, reconnection pass, status messages |
| [comparing.md](comparing.md) | Comparing two models: Archi has nothing, coArchi's conflict dialog (columns, words, tabs), what Beam does otherwise |
| [analysis.md](analysis.md) | Archi's Navigator (Down/Up children rules) and Beam's depth neighbourhood |
| [visualiser.md](visualiser.md) | Archi's Visualiser (depth-first walk, filters, drill down) and Generate View; Beam's visualiser and how it differs |
| [validator.md](validator.md) | "Validate Model" (`com.archimatetool.hammer`): the eight checkers, their order, categories, exact texts and quirks (Archi-created relationships it calls illegal, nesting direction only checked for drawn connections) |
| [labels.md](labels.md) | Label expressions (`TextRenderer`): render loop, recursion limit, escapes, every renderer and prefix, Markdown → text output per snippet, if/nvl colon trap, wordwrap, model tree labels (oracle: `labels.txt`) |
| [templates.md](templates.md) | `.architemplate` format, Save As Template, New Model from Template, thumbnails, id regeneration |
| [workbench.md](workbench.md) | Editor tabs (open, activate, close with the diagram, split) and the model tree's Expand / Collapse; Beam's tabs, split panes and live canvas |
| [canvas.md](canvas.md) | Zoom levels and keys, panning, grid painting, snap to grid and alignment guides, selection and marquee, align/match/default size/z-order (from GEF/Draw2d in `sources/gef`) |

## How Archi is built (one screen)

```
 Eclipse RCP application (OSGi bundles, built by Maven/Tycho: archi/pom.xml)
 ┌──────────────────────────────────────────────────────────────────────────────┐
 │ com.archimatetool.editor   (UI: model tree, GEF diagram editors, properties) │
 │   ├─ model/          EditorModelManager (open/load/save), ArchiveManager      │
 │   │                  (zip+images), ModelChecker, compatibility/ handlers,     │
 │   │                  commands/ (model-level: delete, feature-set, compound)   │
 │   ├─ diagram/        GEF editors: editparts/ (MVC controllers), figures/      │
 │   │                  (Draw2d views), policies/ (edit rules -> Commands),      │
 │   │                  commands/ (diagram commands)                             │
 │   ├─ ui/             ColorFactory, FontFactory, ArchiLabelProvider,           │
 │   │                  factory/ ObjectUIFactory (+ per-type UI providers:       │
 │   │                  default size, colour, figure, icon)                      │
 │   └─ views/tree      TreeModelView + DeleteCommandHandler                     │
 │ com.archimatetool.model    (pure EMF: archimate.ecore, generated I*/impl,     │
 │                             relationships.xml, viewpoints.xml, utils)         │
 │ com.archimatetool.canvas   (Canvas diagrams, own ecore)                       │
 │ com.archimatetool.commandline (headless app + providers: load/create/save)    │
 │ org.opengroup.archimate.xmlexchange (Open Group exchange format I/O)          │
 │ csv, reports, jasperreports, export.svg, modelimporter, templates, …          │
 └──────────────────────────────────────────────────────────────────────────────┘
   jArchi (dropin):  com.archimatetool.script (+ .commandline)  → JS proxies over EMF
   coArchi (dropin): git-based model repository (uses the "folder format", file-format.md §4)
```

The five pillars:
1. **EMF model** (`archi/com.archimatetool.model/model/archimate.ecore`): the single source of
   truth. About 140 EClasses built from mix-in interfaces, with a hand-edited generated
   implementation. Inverse links (concept→relationships, element→diagram objects) are transient lists
   inside the impl classes. → metamodel.md
2. **Persistence** = EMF `XMLResourceImpl` with ExtendedMetaData. The XML is written by EMF, not by a
   hand-written serializer. A ZIP wrapper is added only when images exist. Compatibility handlers
   patch old versions after load. → file-format.md
3. **GEF/Draw2d editors**: an `EditPart` per model object. `EditPolicies` turn user gestures into
   `Command`s, and `Figures` paint (per-type figure delegates, colours from `ColorFactory`).
   EditParts listen to EMF notifications and refresh. → diagram-model.md, rendering.md
4. **Command stack**: one GEF `CommandStack` per model, stored as an EMF adapter on the model
   (`model.getAdapter(CommandStack.class)`) and shared by the tree and all diagrams. Every edit is a
   `Command` with undo/redo. Batch edits use `CompoundCommand`/`NonNotifyingCompoundCommand`.
   → commands-and-editing.md
5. **Rules data**: `relationships.xml` (validity matrix) and `viewpoints.xml` (allowed concepts per
   viewpoint), loaded at runtime. → relationship-rules.md

The headless side: `Archi -application com.archimatetool.commandline.app` runs the
`ICommandLineProvider`s by priority (load/create → import → `--script.runScript` → export → save).
Models are loaded via `IEditorModelManager.load(File)`, which shows no dialogs. → jarchi-bridge.md

## Recommended reading order (for porting)

| # | Read | Why |
|---|---|---|
| 1 | `archi/com.archimatetool.model/model/archimate.ecore` | The whole data model in 475 lines |
| 2 | `.../model/impl/ArchimateModel.java` (`setDefaults`, `getDefaultFolderForObject`), `ArchimateRelationship.java`, `ArchimateConcept.java`, `DiagramModelArchimateObject.java` | The hand-written behaviour (`@generated NOT`) |
| 3 | `.../model/util/ArchimateResourceFactory.java`, `ConverterExtendedMetadata.java`, `UUIDFactory.java` | How files are read and written, legacy names, IDs |
| 4 | Two real files: `archi/tests/com.archimatetool.testsupport/testdata/models/Archisurance.archimate` + one saved by jArchi | Ground truth for the XML |
| 5 | `archi/com.archimatetool.editor/.../editor/model/impl/EditorModelManager.java` (`load`, `saveModel`), `ArchiveManager.java`, `compatibility/*`, `ModelChecker.java` | Load/save pipeline and integrity rules |
| 6 | `archi/com.archimatetool.model/model/relationships.xml` + `util/RelationshipsMatrix.java` + `util/ArchimateModelUtils.java` | Validity rules |
| 7 | `.../editor/model/DiagramModelUtils.java` | Headless geometry: absolute bounds, bendpoints, referencing objects |
| 8 | `.../editor/ui/factory/**` (UI providers), `ui/ColorFactory.java`, `ui/FontFactory.java`, `preferences/PreferenceInitializer.java` | Default sizes, colours, fonts |
| 9 | `.../editor/diagram/figures/elements/*`, `figures/connections/*` | Exact shapes and decorations for SVG |
| 10 | `.../editor/diagram/editparts/*`, `policies/*`, `diagram/commands/*`, `model/commands/*`, `views/tree/commands/DeleteCommandHandler.java` | Editing semantics and referential cleanup |
| 11 | `jarchi/com.archimatetool.script/src/com/archimatetool/script/dom/model/*` | What oracle scripts call |
| 12 | `archi/org.opengroup.archimate.xmlexchange/.../XMLModelExporter.java` | Second (standard) format, absolute coordinates |

## Top design takeaways (details in each file)
1. Persist exactly as EMF does: `xsi:type` names, IDREF attributes, **omitted defaults** (one trap is
   `accessType` 0 = *write*). See file-format.md.
2. String IDs, kept verbatim. One global namespace. New IDs are `id-<32 hex>`.
3. Maintain reverse indexes (relationships per concept, diagram refs per concept) in the core. Archi
   does the same with transient lists.
4. Diagram bounds are parent-relative. -1 means default size. Bendpoints are dual relative offsets
   blended by weight.
5. Load must be lenient: invalid relationships and unknown features are tolerated, and missing
   default folders are added. Save-time integrity checks follow `ModelChecker`.
6. Relationship rules are static data. Compile them with `build.rs` into a bitset table, then add the
   Junction logic in code.
7. Editing goes through one undoable command or transaction log per model. Delete commands compute
   their own cascade.
8. jArchi exercises model, file and rules code. It does **not** exercise GEF rendering or
   interaction. Use exported SVG/PNG from Archi as the rendering oracle.
