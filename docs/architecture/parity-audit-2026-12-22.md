# Parity audit: Archi 5.10 vs Beam (2026-12-22)

Read-only audit of branch `lane-archi-model` at `cf14773`. Archi's user-facing features were listed from
its source. Each one was checked in `web/src`, `crates/`, `web/e2e` and `docs/backlog`. The claims that
matter most were confirmed in the code (marked **verified**).

> **Second look for the MVP acceptance (story 141), 2026-12-23, on `main` after the last lane.**
> Every finding of priority 1 is closed: 93 to 103, and 106, 121 and 125, which were raised to P1. So is
> all the work this audit left out as in progress: 82, 90a to 90g, 14, 24c, and collaboration with the
> server (19.1 to 19.7, 137 to 139). Each was checked against files or geometry from real Archi where
> Archi has the feature; the "Done" tables in `docs/backlog/` name the tests.
>
> **Consciously deferred (not in 0.3.0):** 104, 105, 107 to 120 and 122 (P2); 123, 124 and 126 to 136
> (P3); 146 and 147, found while building. None of them loses data: what Beam does not show stays in the
> file (`tests/roundtrip.rs`). What a user coming from Archi will notice first are line curves and jumps
> (104), connection label positions and plain-connection styles (105), and view references (108): they
> come first after the release. Section 2.5 now holds for those, and for images on figures (107), only.

**Path abbreviations:**

| Short | Full path |
|---|---|
| `ED/` | `sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/` |
| `MD/` | `sources/archi/com.archimatetool.model/src/com/archimatetool/model/` |
| `HV/` | `sources/archi/com.archimatetool.hammer/src/com/archimatetool/hammer/` |
| `ZV/` | `sources/archi/com.archimatetool.zest/src/com/archimatetool/zest/` |
| `JA/` | `sources/jarchi/com.archimatetool.script/src/com/archimatetool/script/` |

Beam paths are relative to the repository root.

**Excluded from this audit (in progress for 0.3.0):** 82, 90a Magic Connector, 90b Format Painter,
90c Find/Replace, 90d Duplicate/Sort, 90e inspector appearance, 90f Manhattan router,
90g (select same type, Paste Special, copy as image, print, full screen), 14 Specializations Manager,
24c, and collaboration/server.

## 1. Proposed stories: summary

Numbers start at 93, the next free number. They are grouped by priority. P1 means an everyday Archi
user would miss it in the MVP.

| # | Title | Type | Prio | Epic |
|---|---|---|---|---|
| 93 | Delete in the model tree acts on the open view, not the model | Bug | P1 | E2 |
| 94 | In-place name editing on the canvas and in the tree (F2, new objects start editing) | F | P1 | E1 |
| 95 | Relationship and junction attributes in the inspector (access, strength, directed, And/Or) | F | P1 | E1 |
| 96 | An Or junction is drawn as an And junction | Bug | P1 | E1 |
| 97 | Change the type of elements and relationships (Archi's "Set Concept Type") | F | P1 | E1 |
| 98 | Drop from the model tree like Archi: connections, several items, relationships, views | F | P1 | E1 |
| 99 | Reuse an existing relationship when connecting | F | P1 | E1 |
| 100 | Legend: render, create, options | F | P1 | E1 |
| 101 | Note and group border types | F | P1 | E1 |
| 102 | Model tree: multi-selection, cut/paste, keyboard | F | P1 | E2 |
| 103 | Model tree order and labels like Archi (sorted, relationship ends, unused in italics) | F | P1 | E2 |
| 104 | Line curves and line jumps on connections | F | P2 | E1 |
| 105 | Connection label position; plain-connection line style and arrowheads | F | P2 | E1 |
| 106 | A stored line colour on elements overrides the derived colour; edit "derive" | Bug | P2 | E1 |
| 107 | Icons and images on figures: icon colour, visibility, custom image, image object | F | P2 | E1 |
| 108 | View references: draw, open and rename like Archi | F | P2 | E1 |
| 109 | Relationship tools in the palette (one per type) | F | P2 | E1 |
| 110 | Quick Add: new element at the pointer (Shift+A) | F | P2 | E1 |
| 111 | Invert connection direction | F | P2 | E1 |
| 112 | Delete from View, keep children | F | P2 | E1 |
| 113 | Specializations in the palette | F | P2 | E6 |
| 114 | Properties table like Archi's (multi-selection, New Multiple, Sort, value suggestions, links) | F | P2 | E1 |
| 115 | Properties Manager: rename or delete a property key in the whole model | F | P2 | E6 |
| 116 | Generate View For… from the tree and the canvas (Ctrl+G) | F | P2 | E5 |
| 117 | Search and filter like Archi's search widget | F | P2 | E2 |
| 118 | Outline: overview of the open view | F | P2 | E2 |
| 119 | Validator: choose the checks; act on several issues | F | P2 | E5 |
| 120 | Script library: kept scripts, Scripts context menu, shortcut keys | F | P2 | E4 |
| 121 | Files written by scripts with `$.fs.writeFile` are lost | Bug | P2 | E4 |
| 122 | jArchi dialogs (`window.*`) and `require()` | F | P2 | E4 |
| 123 | Warn when a reconnection changes other views | F | P3 | E1 |
| 124 | Drawing gestures: size on create, Shift constraints, resize several | F | P3 | E1 |
| 125 | A junction can be resized | Bug | P3 | E1 |
| 126 | Canvas selection and keys: Select All with connections, marquee modes, Viewpoint ▸, Ctrl+/, Alt+Enter | F | P3 | E1 |
| 127 | Tooltips on figures | F | P3 | E1 |
| 128 | Model tree extras: drop a file to open, Visible Folders, Go Into, Link to View | F | P3 | E2 |
| 129 | Archi's diagram defaults in Settings | F | P3 | E2 |
| 130 | Dark theme, following the system | F | P3 | E2 |
| 131 | Help: user guide and context help | F | P3 | E2 |
| 132 | ArchiMate Relationships table | F | P3 | E6 |
| 133 | Template gallery: built-in templates and "My Templates" | F | P3 | E6 |
| 134 | Open Exchange export: Dublin Core metadata | F | P3 | E3 |
| 135 | Document report like Archi's Jasper report (DOCX/PDF) | F | P3 | E3 |
| 136 | jArchi priority C: type change, merge, duplicate, view references, rendering | F | P3 | E4 |

**Additions to existing or in-progress stories** (no new number):

- **90e:** Beam does not *render* font, line width, alpha, outline alpha or gradient yet. `RenderNode`
  has no such fields, and `render.ts` uses a fixed font. 90e must include rendering, not only the
  inspector fields. Add the figure line style (`lineStyle`: solid, dashed, dotted, none;
  `ED/propertysections/LineSection2`, `LineStyleComposite`).
- **90g:** add the Visualiser's "Copy As Image to Clipboard" (`ZV/CopyZestViewAsImageToClipboardAction`).
- **14:** assigning a specialization in the inspector is in scope. The palette group is 113.
- **43b:** add Quick Switch (Ctrl+E, a list of open views) and Next/Previous View.
- **67:** accept Archi's CLI option names (`--loadModel`, `--csv.export`, `--xmlexchange.export`,
  `--importModel`, `--html.createReport`, `--jasper.*`), so Archi CI pipelines port unchanged.

**Different, but it does not matter** (no story): header buttons plus context menus instead of a menu
bar; Recent ▾ (models kept in the browser) instead of Archi's MRU file list; autosave instead of `.bak`;
arrow keys nudge instead of walking the selection (deliberate, `knowledge/archi-internals/canvas.md` §6);
a single click in the tree opens a view; up/down buttons instead of dragging property rows; Junction sits
in the "Other" palette group; a selected connection is thickened; no BMP image export; fixed SVG/PDF
options.

## 2. Findings by area

Each area lists what is done (with its proof) and what is planned or in progress. "Gaps" names the
stories that cover what is missing or different. **Verified** means the claim was confirmed in the code.

### 2.1 Workbench and menus (`ED/actions/ArchiActionBarAdvisor`, `ED/plugin.xml`)
- **Done:**
  - New, Open (Ctrl+O), Save (Ctrl+S, as a download), close tabs, Undo/Redo, Cut/Copy/Paste, Delete,
    Select All, Properties, About, dirty marker and discard prompt (`main.ts` `commonEntries` and the
    keydown handler; `workbench.spec.ts`, `tabs.spec.ts`).
  - New from Template and Save As Template (`template.rs`, `templates.spec.ts`).
- **Planned or in progress:** Save As to a file (63); several models and Close Model (53); Print, full
  screen, Find/Replace, Paste Special, Duplicate (90).
- **Gaps:** theme 130, help 131, Relationships table 132, Outline 118, template gallery 133, Quick
  Switch (added to 43b).
- **Not applicable:** update check, proxy, plug-in manager (36), user data folder.

### 2.2 Model tree (`ED/views/tree/`)
- **Done:** New ▸ Folder/View/element types (`folderEntries`, `structure.spec.ts`); drag to move within
  one top-level folder; Expand/Collapse (43); viewpoint greying (15); folder label expressions (31);
  search by name, documentation and property value (`workbench.spec.ts`); tree → view selection.
- **In progress:** Duplicate and Sort Folder (90d), Find/Replace (90c).
- **Gaps:**
  - Delete key, Bug 93 (verified)
  - in-place rename, 94
  - multi-selection, Cut/Paste and keyboard, 102
  - sorted order, relationship labels and unused concepts in italics, 103
  - full search widget, 117
  - Generate View For… (Beam has it only in the Visualiser), 116
  - Link to View, Visible Folders, Go Into and dropping a file, 128

### 2.3 Diagram editor (`ED/diagram/`)
- **Done:**
  - Palette by layer; click or drag to create; Note and Group.
  - Connect, offering only valid relationships.
  - Nesting ARM dialogs (`nest_oracle.rs`, `nesting.spec.ts`) and hidden nested connections.
  - Reconnect (12), connection to connection (38), bendpoints, copy/paste (13).
  - Zoom, grid, snap (16); align, match, distribute, z-order (17).
  - Delete from View / from Model, Select in Model Tree, image export (18).
  - Viewpoint ghosting (15), hints (26), label expressions (31).
- **In progress:** 82, 90a/b/f/g. **Planned:** Sketch and Canvas (39).
- **Gaps:**
  - verified:
    - direct edit, 94
    - Set Concept Type, 97 (nothing in Beam or the backlog)
    - drop rules, 98
    - reuse an existing relationship, 99
    - Legend, 100 ("legend" appears nowhere in the core or web)
    - view references, 108
  - not verified separately:
    - typed relationship tools, 109
    - Quick Add, 110
    - Invert, 111
    - Delete keeping children, 112
    - specializations palette, 113
    - reconnect warning, 123
    - gestures, 124
    - junction resize, Bug 125
    - Select All and menu keys, 126
    - tooltips, 127

### 2.4 Properties view (`ED/propertysections/`)
- **Done:** name, documentation, purpose, note text, viewpoint, label expressions, properties table
  (add, edit, reorder, remove; key suggestions), Model Relations, Used in Views, figure type,
  fill/line/font colour, text alignment and position, connection "show name" (`inspector.ts`,
  `properties_oracle.rs`).
- **In progress:** font, line width, alpha, gradient, border colour (90e); specialization (14).
- **Planned:** Markdown (32). Lock is Canvas-only (39).
- **Gaps:**
  - access, strength, directed and junction type, 95 (verified)
  - border types, 101
  - line colour "derive", Bug 106
  - icon and image sections, 107
  - connection label position and line style, 105
  - properties table extras, 114
  - Properties Manager, 115
  - legend options, 100

### 2.5 Archi files that look different in Beam today
A model drawn in Archi renders differently in Beam when it uses any of these:

- legends: an empty note (100)
- Or junctions (96)
- borderless or rectangle notes, rectangle groups (101)
- line curves and jumps: on by default in Archi, so every view with bendpoints or crossings (104)
- connection label positions; dashed or arrowed plain connections (105)
- a stored element `lineColor` (106)
- icon colour and visibility (107)
- view references (108)
- fonts, line width, alpha, gradient (90e)

Add each case to the notation fixture (`tests/build-fixture-*.ajs`) so that the screenshots catch them.

### 2.6 Preferences (`ED/preferences/*PreferencePage`, defaults in `PreferenceInitializer`)
- **Done:** grid, snap and guides (Settings ▸ Canvas). ARM, viewpoint, anchor and label-background
  behaviour is fixed at Archi's defaults (`arm.rs`, `anchors.rs`).
- **Planned:** colour scheme (35, waiting for the user).
- **Gaps:**
  - edit name on create (default on), 94
  - unused concepts in italics (on), 103
  - line curves and jumps (on), 104
  - specializations in the palette (on), 113
  - tooltips (on), 127
  - reconnect warning (on), 123
  - Validator checks, 119
  - default figure, size, fonts and ARM types, 129
  - theme, 130
- **Not applicable:** MRU size, backup, animation, proxy, browser.

### 2.7 Analysis (`HV/`, `ZV/`, `ED/views/navigator/`)
- **Done:** Navigator (27); Validator with Archi's 8 checkers and texts (20, oracle
  `tests/probe-validator.ajs`); Visualiser, more than Archi (42); Hints (26).
- **Planned:** Visualiser Manhattan router (42b).
- **Gaps:** Validator preferences and multi-select Reveal, 119; Generate View, 116; Outline, 118;
  dragging from the Navigator, part of 98; Visualiser copy as image, added to 90g.

### 2.8 Import, export, reports
- **Done:** CSV, Open Exchange, Model Importer, image export (PNG/JPEG/SVG/PDF), archive format, table
  export (3–8, 18, 41; byte-identical oracle tests in `exchange_*.rs`).
- **Planned:** ZIP merge bug (62), save back to the file (63), HTML report (33/21), CLI (67).
- **Gaps:** Open Exchange Dublin Core metadata, 134; Jasper reports, 135.

### 2.9 Scripting (jArchi, `JA/`)
- **Done:** core API and console (9, 10; `scripts.spec.ts`).
- **Planned:** priority B (64).
- **Gaps:**
  - `$.fs.writeFile` output lost, Bug 121 (verified)
  - `window.*` dialogs and `require()`, 122
  - Scripts Manager, 120
  - type change, merge, duplicate, view references and rendering, 136

## 3. Proposed stories

### 93 · Delete in the model tree acts on the open view, not the model · Bug · P1
- **Epic:** E2
- **Why:** in Archi, Delete in the tree deletes from the model, and asks first when the concept
  appears in views (`ED/views/tree/TreeModelView.registerGlobalActions` → `actions/DeleteAction`;
  `DeleteCommandHandler.hasDiagramReferences`; `SHOW_WARNING_ON_DELETE_FROM_TREE`, default on).
  - In Beam, a tree click calls `selectOnView` (`web/src/main.ts`), which replaces the *canvas*
    selection, and the global Delete key runs `deleteFromView`.
  - So Delete after a tree click removes the figure from the open view, or does nothing. Verified.
- **Acceptance:**
  - With focus in the tree, Delete removes the selected concept, view or user folder from the model
    after a confirm that names its view references. One undo step.
  - Delete on the canvas still means "from view".
  - Playwright: click the tree row of an element on the open view, press Delete. The concept count
    drops by one, and no other figure is removed.

### 94 · In-place name editing on the canvas and in the tree · F · P1
- **Epic:** E1
- **Why:**
  - Archi edits names on the figure: a click on a selected figure's label, a double-click on the
    label, or F2 (`ED/diagram/editparts/ArchimateElementEditPart.performRequest`, `GroupEditPart`,
    `DiagramConnectionEditPart`; F2 = RENAME in `AbstractDiagramEditor.createActions`).
  - Notes edit multi-line (`directedit/MultiLineTextDirectEditManager`).
  - New objects open in editing (`CreateDiagramObjectCommand.editNameOfNewObject`,
    `EDIT_NAME_ON_NEW_OBJECT`, default on).
  - The tree renames in place (`views/tree/actions/RenameAction`).
  - Beam uses `prompt()` (`main.ts` `rename`, `renameConcept`), and new figures keep "Business Actor"
    (`createAt`). Verified.
- **Acceptance:**
  - An edit box over the label opens on: a click on a selected label, a double-click on the label,
    F2 (canvas and tree). Enter or a click outside commits one "Rename" step; Esc cancels.
  - Notes edit multi-line in place (Ctrl+Enter commits). Connection names edit at their label.
  - New elements, groups and notes (palette, drop, Quick Add 110) open in editing, with the default
    name selected.
  - A double-click off the text focuses the inspector.
  - Rewrite the rename tests in `editing.spec.ts`.

### 95 · Relationship and junction attributes in the inspector · F · P1
- **Epic:** E1
- **Why:** read/write access and directed association are everyday ArchiMate. Archi edits them in
  `AccessRelationshipSection`, `InfluenceRelationshipSection`, `AssociationRelationshipSection` and
  `JunctionTypeSection` (`ED/propertysections/`). Beam renders them, and the core has `SetAttribute`
  (`edit/command.rs`), but `inspector.ts` has no control, so only scripts can set them. Verified.
- **Acceptance:**
  - Controls:
    - Access type: Write (the default), Read, Access, Read/Write.
    - Influence strength: text.
    - Association: Directed checkbox.
    - Junction: And/Or.
  - A multi-selection of one type changes in one undo step.
  - Oracle: `accessType`, `strength`, `directed="true"` and `type="or"` are written exactly as Archi
    writes them (default omitted), and a jArchi probe reads them back.

### 96 · An Or junction is drawn as an And junction · Bug · P1
- **Epic:** E1
- **Why:** Archi draws an Or junction as an outline circle in the line colour
  (`ED/diagram/figures/elements/JunctionFigure.paintFigure`, `OR_JUNCTION_TYPE`). `render.ts` `drawNode`
  always fills it, and `RenderNode` carries no junction type. Verified.
- **Acceptance:**
  - An Or junction in the notation fixture (built with jArchi) renders as an outline with
    stroke = line colour, in screenshots and in SVG/PNG export.
  - And junctions are unchanged.

### 97 · Change the type of elements and relationships (Archi's "Set Concept Type") · F · P1
- **Epic:** E1
- **Why:** Archi 5 has "Set Concept Type ▸ layer ▸ type" for elements and "Relations ▸ type" for
  relationships (`ED/actions/SetConceptTypeExtensionContributionFactory`,
  `ED/model/commands/SetConceptTypeCommandFactory`). Beam has neither the feature nor a story. Archi's
  rules:
  - It creates a new concept (new id). Name, documentation, properties and features are copied; the
    specialization is not.
  - The folder is kept if it lies in the new type's default folder; otherwise the concept moves to
    that default folder (`getFolderForNewConcept`).
  - Relationship ends are re-pointed. Every figure points to the new concept, with the default figure
    type for it.
  - Relationships that become invalid turn into Associations, after a confirm. Optionally
    "(Changed from X)" is added to their documentation (`ADD_DOCUMENTATION_NOTE_ON_RELATION_CHANGE`).
  - A relationship type is offered only where it stays valid (`isValidTypeForRelationship`).
  - One undo step.
- **Acceptance:**
  - "Change Type ▸" in the canvas and tree menus, for one or several concepts.
  - A Rust test per rule.
  - Oracle: the same change made with jArchi `concept.type = "…"` in real Archi gives the same XML
    tree, apart from the new ids.

### 98 · Drop from the model tree like Archi: connections, several items, relationships, views · F · P1
- **Epic:** E1
- **Why:** `ED/diagram/policies/ArchimateDNDEditPolicy.getDropCommand`:
  - Dropped elements get connections to figures already on the view. No connections with Ctrl held
    (`ADD_ELEMENT_CONNECTIONS` in `dnd/ArchimateDiagramTransferDropTargetListener`).
  - A dropped relationship adds its missing ends and its connection (`addRelationshipConcepts`).
  - A dropped view becomes a view reference (`AddDiagramModelReferenceCommand`).
  - Several items are laid out at x += 150, wrapping after 400, y += 100.

  Beam accepts one element and adds no connections: canvas `dragover` takes only
  `ELEMENT_MIME`/`PALETTE_MIME`, and `cmd_add_to_view` runs ARM only for a container. Verified.
- **Acceptance:**
  - Dropping an element next to its neighbours on a view draws the connections. With Ctrl held,
    none.
  - A relationship drop adds both ends and the connection. A view drop creates a
    `DiagramModelReference`.
  - A multi-item drop uses Archi's grid (needs 102).
  - One undo step.
  - Oracle: Archi loads the saved file, and a probe reports the same objects and connections in the
    same order.
  - P3 part: the same drop from Navigator rows (`views/navigator/NavigatorViewerDragHandler`).

### 99 · Reuse an existing relationship when connecting · F · P1
- **Epic:** E1
- **Why:** if a relationship of the chosen type already links the two concepts, Archi offers
  "Select" (reuse it) or "New" (`ED/diagram/commands/CreateDiagramArchimateConnectionWithDialogCommand.checkToReuseExistingRelationship`,
  `ChooseRelationDialog`). Beam always dispatches `createConnection` (`showRelationshipMenu`;
  verified). Models fill with duplicates that the Validator then reports.
- **Acceptance:**
  - A dialog lists the existing relationships.
  - "Select" adds only a connection to the chosen relationship (`AddRelationshipToView`). "New"
    creates one.
  - Undo removes only what was added.
  - Oracle: a probe finds one relationship with two diagram connections.
  - Works with Connect, the palette tools (109) and the Magic Connector (90a).

### 100 · Legend: render, create, options · F · P1
- **Epic:** E1
- **Why:** Archi 5.10's Legend is a note with the feature `legend`. It lists the concept types and
  specializations used on the view, with their icons.
  - Model: `MD/IDiagramModelNote.isLegend`, `ILegendOptions`.
  - Drawing: `ED/diagram/figures/diagram/LegendGraphics`.
  - Options (`propertysections/LegendSection`): elements, relations, specializations, rows per column
    (15), width offset, sort Name/Category, colours None/Core/User.
  - Defaults: `preferences/LegendPreferencePage`.
  - Palette: `createExtrasGroup`; default size 210×320.

  Beam draws a legend as an empty dog-ear note. "legend" appears nowhere in the core or web. Verified.
- **Acceptance:**
  - P1 part: a legend from a jArchi-built fixture renders like Archi (compare with jArchi
    `renderViewAsBase64` of the view); it updates when the view changes; a palette entry.
  - P2 part, may split: inspector options. Oracle: the `legend` feature string is identical to
    Archi's.

### 101 · Note and group border types · F · P1
- **Epic:** E1
- **Why:** borderless notes are a common way to title Archi views. Archi offers note borders Dog
  Ear / Rectangle / None (`ED/propertysections/NoteBorderTypeSection`) and group borders Tabbed /
  Rectangle (`GroupBorderTypeSection`). Beam always draws dog-ear notes and tabbed groups (`render.ts`
  `noteFigure`, `groupFigure`).
- **Acceptance:**
  - The five variants render as in Archi (jArchi fixture, screenshots).
  - An inspector choice for a multi-selection.
  - Oracle: `borderType` is written as Archi writes it, and omitted at the default.

### 102 · Model tree: multi-selection, cut/paste, keyboard · F · P1
- **Epic:** E2
- **Why:** Archi's tree is multi-select (`ED/views/tree/TreeModelViewer`, `SWT.MULTI`), and every tree
  action works on the whole selection. Cut/Paste moves objects (`actions/CutAction`, `PasteAction`,
  `TreeModelCutAndPaste`), and Enter opens a view (`TreeModelView.handleOpenAction`). Beam's rows are
  single-click only (`main.ts` `itemRow`).
- **Acceptance:**
  - Ctrl/Shift+click selects rows.
  - Drag, or Ctrl+X then Ctrl+V on a folder, moves all of them in one undo step, under Archi's
    same-top-level-folder rule.
  - Delete (93), Change Type (97), Generate View (116) and a drop on a view (98) take the whole
    selection.
  - Arrows, Enter and F2 work (shared with 83).
  - Playwright tests.

### 103 · Model tree order and labels like Archi · F · P1
- **Epic:** E2
- **Why:**
  - Order: folders first, then alphabetical (Collator) on the shown label; top-level folders fixed
    (`ED/views/tree/TreeModelViewer` comparator; `TREE_ALPHANUMERIC_SORT`).
  - Relationship rows read "name (source - target)", with the default name when blank
    (`ModelTreeViewerLabelProvider.getText`).
  - Concepts on no view are italic (`HIGHLIGHT_UNUSED_ELEMENTS_IN_MODEL_TREE`, default on).
  - Beam shows document order (`folder_node`, `crates/archimate-wasm/src/lib.rs`) and "(Serving)" for
    unnamed relationships.
- **Acceptance:**
  - A unit test of the order against Archi's comparator, including folder label expressions.
  - Relationship labels like Archi's.
  - Italics update live after "add to view" and "delete from view".
  - A Playwright screenshot.

### 104 · Line curves and line jumps on connections · F · P2
- **Epic:** E1 · **Why:** both are on by default in Archi (`ED/preferences/PreferenceInitializer` l.64–65; `figures/connections/RoundedPolylineConnection`). Beam has neither (`knowledge/archi-internals/rendering.md` l.272), so every view with bendpoints or crossings looks different.
- **Acceptance:** Arcs r ≤ 14 at bendpoints and jumps r = 5 (`rendering.md` l.190–195); Both can be switched off in Settings; Screenshots and image export match Archi's export of a fixture.

### 105 · Connection label position; plain-connection line style and arrowheads · F · P2
- **Epic:** E1 · **Why:** Archi places a connection's label at the source, middle or target (`textPosition`), plus an offset (`textRelativePosition`): `ED/propertysections/DiagramConnectionLabelPositionSection`, `…RelativePositionComposite`; Plain connections have dash styles and head/tail arrows as `type` bit flags (`DiagramConnectionLineStyleSection`, `figures/diagram/LineConnectionFigure`); Beam always puts the label in the middle and draws plain connections solid without arrows (`render.ts` `connectionStyle`).
- **Acceptance:** All positions, offsets and `type` combinations render at Archi's locators (jArchi fixture, screenshots); Inspector controls; Oracle on the attributes.

### 106 · A stored line colour on elements overrides the derived colour; edit "derive" · Bug · P2
- **Epic:** E1 · **Why:** Archi uses `lineColor` only when the feature `deriveElementLineColor` (default true) is false (`ED/diagram/figures/AbstractDiagramModelObjectFigure.getLineColor`). Its Line section has a "Derive from fill colour" toggle (`LineColorComposite`). Beam draws any stored `lineColor` (`render.ts` `n.line_color ?? derivedLine(fill)`) and hides line colour for elements. Verified.
- **Acceptance:** Fixture A (`lineColor` set, feature at its default) renders the derived colour; Fixture B (feature false) renders `lineColor`; Check notes and groups too; Line colour plus a Derive checkbox in the inspector; Oracle on the feature.

### 107 · Icons and images on figures: icon colour, visibility, custom image, image object · F · P2
- **Epic:** E1 (with 14) · **Why:** Archi's sections for this are in `ED/propertysections/`: `IconSection`: image, 9 positions plus Fill; `ImageSourceSection`: from the specialization or custom; `IconVisibleSection` (`iconVisible`) and `IconColorSection` (`iconColor`); `DiagramModelImageSection` and `ImageManagerDialog`. Beam renders image, position and source, but not icon colour or visibility, and edits none of it.
- **Acceptance:** Render `iconColor` and `iconVisible`; An image chooser (model images or upload) for figures and image objects; position and source selects; Oracle on `imagePath`, `imagePosition` and the features. An archive save keeps the images.

### 108 · View references: draw, open and rename like Archi · F · P2
- **Epic:** E1 · **Why:** Archi draws a diagram icon on a view reference (`ED/diagram/figures/diagram/DiagramModelReferenceFigure`); A double-click opens the view (`editparts/diagram/DiagramModelReferenceEditPart.performRequest`); The reference's name *is* the view's name (`MD/impl/DiagramModelReference.getName/setName`); Beam draws a plain box and opens the rename prompt. `cmd_rename` (`edit.rs`) writes a `name` onto the reference itself, so the label does not change. Verified.
- **Acceptance:** Drawn like Archi; A double-click opens the view's tab; Rename renames the view. No `name` on the reference (oracle: same XML as Archi after jArchi `view.name = …`); Creation by drop (98).

### 109 · Relationship tools in the palette · F · P2
- **Epic:** E1 · **Why:** Archi has one palette tool per relationship type, filtered by the viewpoint (`ED/diagram/ArchimateDiagramEditorPalette.createArchimateRelationsGroup`). Invalid ends show a "no" cursor (`ArchimateDiagramConnectionPolicy.isValidConnection`). Beam's Connect asks for the type after the target: it works, but it is not the Archi habit. Raise to P1 if habit parity is the goal.
- **Acceptance:** A Relations group in Archi's order, with its icons; An armed type creates that relationship; invalid ends are marked while hovering and refused; Falls back to Select per 82; Playwright.

### 110 · Quick Add: new element at the pointer (Shift+A) · F · P2
- **Epic:** E1 · **Why:** `ED/diagram/actions/NewElementHandler` (Shift+A, or Alt-click with `SHOW_QUICK_ADD_ON_TRIGGER`) shows a filterable list of the types the viewpoint allows, plus Junction, Note, Group and Legend.
- **Acceptance:** Shift+A opens the list at the pointer; typing filters; Enter creates the element there, nested with ARM over a container, and starts name editing (94); Esc closes; Playwright.

### 111 · Invert connection direction · F · P2
- **Epic:** E1 · **Why:** `ED/diagram/actions/InvertConnectionAction` and `InvertConnectionCommand` swap source and target, update every diagram connection and reverse its bendpoints. The action is enabled only when the inverse is valid.
- **Acceptance:** A menu entry, disabled when invalid. One undo step; Oracle: XML equal to `InvertConnectionCommand` run headless via jArchi `Java.type`, including the order of the connection lists.

### 112 · Delete from View, keep children · F · P2
- **Epic:** E1 · **Why:** `ED/diagram/actions/DeleteContainerAction` removes a group or element figure and moves its children to its parent, at their absolute positions (`ChangePositionCommand`). It is enabled only for containers with children.
- **Acceptance:** Children stay in place on screen; The removed figure's connections go; the children's stay; One undo step; Archi loads the result (probe).

### 113 · Specializations in the palette · F · P2
- **Epic:** E6 · **Why:** `ArchimateDiagramEditorPalette.createSpecializationsGroup` adds one entry per specialization, with its image (`SHOW_SPECIALIZATIONS_IN_PALETTE`, default on). Story 14 does not cover the palette.
- **Acceptance:** The group appears when the model has specializations; An entry creates the concept with the profile set. A relationship entry acts as a connection tool; Oracle: same XML as jArchi `createElement` + `specialization`; Depends on 14.

### 114 · Properties table like Archi's · F · P2
- **Epic:** E1 · **Why:** `ED/propertysections/UserPropertiesSection` offers: common properties of a multi-selection (`getCommonProperties`); New Multiple… (`NewMultiplePropertiesAction`); Sort (`SortPropertiesCommand`); value suggestions per key (`getAllUniquePropertyValuesForKeyForModel`); links that open in the browser. Beam inspects only the first selected object (`main.ts` `inspectSelection`).
- **Acceptance:** With 3 objects selected, the common keys show. An edit or a new property applies to all three in one undo step. Differing values show "(multiple values)"; New Multiple, Sort, value suggestions, and an open-link icon on `http(s)` values; Oracle on the saved properties.

### 115 · Properties Manager: rename or delete a property key in the whole model · F · P2
- **Epic:** E6 · **Why:** Tools ▸ Properties Manager (`ED/actions/ShowPropertiesManagerHandler`, `ED/propertysections/UserPropertiesManagerDialog`) lists keys with usage counts and renames or deletes them everywhere, in one command. 14b is broader and waits for the user.
- **Acceptance:** Applies to concepts, views, folders, the model and figures, in one undo step; Oracle: the same file as real Archi after the same rename done by a jArchi script.

### 116 · Generate View For… from the tree and the canvas (Ctrl+G) · F · P2
- **Epic:** E5 · **Why:** Archi offers it in the tree and on the canvas (`ED/views/tree/actions/GenerateViewAction`, `ED/diagram/actions/GenerateViewAction`): Dialog (`ED/tools/GenerateViewDialog`): name, viewpoint, "Add all available connections"; Layout (`GenerateViewCommand`): selected elements at x = 20, neighbours in columns from x = 170 (`knowledge/archi-internals/visualiser.md` §2). Beam generates only from the Visualiser graph.
- **Acceptance:** Menu entry and Ctrl+G for the selected elements; Archi's dialog; the view opens; Oracle: bounds and connections equal Archi's command (like `tests/probe-generated-view.ajs`).

### 117 · Search and filter like Archi's search widget · F · P2
- **Epic:** E2 · **Why:** `ED/views/tree/search/SearchWidget.createToolBar` filters by: Name, Documentation, Property Value, several property keys, Specializations; element types, Relations, Views; Show All Folders, Match Case, Regular Expression, Reset. The result is the filtered tree. Beam has one key, a layer scope, a lower-case substring and a flat list (`query.rs` `search`).
- **Acceptance:** Each option is tested in `query.rs` and Playwright; Results keep the folder path. An invalid regex shows a hint. Options are remembered.

### 118 · Outline: overview of the open view · F · P2
- **Epic:** E2 · **Why:** `ED/diagram/OverviewOutlinePage` (GEF ScrollableThumbnail; `ED/actions/ShowOutlineViewHandler`). Large views are hard to navigate without it.
- **Acceptance:** A panel shows the active view scaled down, with the visible rectangle; Clicking or dragging in it scrolls the canvas; It follows edits, zoom and tab changes; Playwright.

### 119 · Validator: choose the checks; act on several issues · F · P2
- **Epic:** E5 · **Why:** `HV/preferences/ValidatorPreferencePage` has 8 switches. The Validator view is multi-select, and Reveal selects every object of the chosen issues (`ValidatorView.selectObjects`). Beam always runs all checks (`validator.ts`) and handles one row.
- **Acceptance:** Settings ▸ Validator with the 8 checkboxes; Output equals Archi's with the same switches (oracle: `tests/probe-validator.ajs` with the preferences set); Reveal on several issues selects all their objects, so all unused elements can be deleted at once (with 102).

### 120 · Script library: kept scripts, Scripts context menu, shortcut keys · F · P2
- **Epic:** E4 · **Why:** jArchi's Scripts Manager (`JA/views/scripts/ScriptsFileViewer`, `RunScriptAction`, `MarkFolderHiddenAction`) keeps scripts, lists them in context menus and gives each a shortcut. Beam forgets scripts on reload (`jarchi/console.ts` keeps them in memory).
- **Acceptance:** Scripts and folders are kept in IndexedDB; A "Scripts ▸" submenu in the tree and canvas menus runs a script on the selection; A shortcut per script; New Script; Playwright.

### 121 · Files written by scripts with `$.fs.writeFile` are lost · Bug · P2
- **Epic:** E4 · **Why:** jArchi writes a real file (`JA/dom/jarchi/FS.writeFile`). Beam puts it into `opts.files` (`web/src/jarchi/runtime.ts`), a copy that `worker.ts` never posts back. Report and CSV scripts silently produce nothing. Verified.
- **Acceptance:** The files are offered for download after the run (several as a ZIP) and named in the console; `encoding "BASE64"` writes binary; A test in `scripts.spec.ts`.

### 122 · jArchi dialogs (`window.*`) and `require()` · F · P2
- **Epic:** E4 · **Why:** jArchi's `js/init.js` defines `window.alert/confirm/prompt/promptSelection/promptOpenFile/promptSaveFile/promptOpenDirectory`, and `JSProvider.createScriptEngine` adds CommonJS `require`. Many community scripts use them. Beam has no `window` global, only `load()`.
- **Acceptance:** A modal in the page while the worker waits; `require('./x.js')` resolves against the script folder; An oracle script with fixed answers prints what Archi prints.

### 123 · Warn when a reconnection changes other views · F · P3
- **Epic:** E1 · **Why:** `ED/diagram/policies/ArchimateDiagramConnectionPolicy` (`SHOW_WARNING_ON_RECONNECT`, on).
- **Acceptance:** A confirm when the relationship is on other views; Cancel changes nothing; A Settings toggle; `reconnect.spec.ts`.

### 124 · Drawing gestures: size on create, Shift constraints, resize several · F · P3
- **Epic:** E1 · **Why:** these are GEF behaviours Beam lacks. Beam shows resize handles only for a single selection; `CreationTool`: drag out the size (the core already takes `size`); `DragEditPartsTracker.MODIFIER_CONSTRAINED_MOVE`: Shift moves along one axis; `ResizeTracker.MODIFIER_CONSTRAINED_RESIZE`: Shift keeps the ratio; every selected figure resizes.
- **Acceptance:** each gesture works, snapped as in Archi; tested in `arrange.spec.ts`.

### 125 · A junction can be resized · Bug · P3
- **Epic:** E1 · **Why:** Archi's junction is not resizable (`LeafEditPart` → `NonResizableEditPolicy`). Beam draws 8 handles on it (`render.ts`).
- **Acceptance:** no resize handles on a junction, which can still be moved; Playwright.

### 126 · Canvas selection and keys: Select All with connections, marquee modes, Viewpoint ▸, Ctrl+/, Alt+Enter · F · P3
- **Epic:** E1 · **Why:** Archi has each of these; Beam's Ctrl+A selects figures only; `ED/diagram/actions/SelectAllAction`: also selects connections; `AbstractPaletteRoot.createMarqueeSelectionStack`: 6 marquee modes; `ArchimateDiagramEditorContextMenuProvider`: a Viewpoint ▸ submenu; `plugin.xml`: M1+/ runs Default Size; Eclipse: Alt+Enter opens Properties.
- **Acceptance:** each one works as in Archi (default marquee unchanged); Playwright.

### 127 · Tooltips on figures · F · P3
- **Epic:** E1 · **Why:** `ED/diagram/figures/AbstractDiagramModelObjectFigure.getToolTip` shows the name and "Type: X" (`VIEW_TOOLTIPS`, on). Beam has tooltips only on connections.
- **Acceptance:** hovering shows name and type (type alone when unnamed); a Settings toggle.

### 128 · Model tree extras: drop a file to open, Visible Folders, Go Into, Link to View · F · P3
- **Epic:** E2 · **Why:** Archi's tree (`ED/views/tree/`) has: dropping a file to open it (`TreeModelViewerDragDropHandler.addFileObjects`); Visible Folders (`FolderFilterAction`); Go Into (`DrillDownAdapter`); Link to View (`actions/LinkToEditorAction`, `TreeSelectionSynchroniser`).
- **Acceptance:** A dropped `.archimate` opens, after asking about unsaved changes; Hidden folders are remembered; Go Into roots the tree at a folder; With Link on, the tree reveals the canvas selection; Playwright.

### 129 · Archi's diagram defaults in Settings · F · P3
- **Epic:** E2 · **Why:** Archi's preference pages in `ED/preferences/`: `DiagramFiguresPreferencePage`: figure per type; `DiagramAppearancePreferencePage`: size, word wrap, alignment, gradient; `FontsPreferencePage`; `ConnectionsARMPreferencePage`: relationships offered or hidden on nesting. Beam hard-codes Archi's defaults.
- **Acceptance:** each setting acts as in Archi; oracle on created figures (e.g. `type="1"`).

### 130 · Dark theme, following the system · F · P3
- **Epic:** E2 · **Why:** `com.archimatetool.editor.themes`, `ED/preferences/AppearancePreferencePage`. `style.css` has light tokens only.
- **Acceptance:** Light, Dark or System; Figures keep their model colours; Contrast AA (with 83); screenshots of both themes.

### 131 · Help: user guide and context help · F · P3
- **Epic:** E2 · **Why:** `com.archimatetool.help` (`toc.xml`, `help/Text/*.html`, `contexts.xml`, F1).
- **Acceptance:** A searchable guide adapted from Archi's MIT texts, with attribution; F1 or "?" opens the current panel's topic; Texts in the language files.

### 132 · ArchiMate Relationships table · F · P3
- **Epic:** E6 · **Why:** Help ▸ ArchiMate Relationships (`ArchiActionBarAdvisor.fActionShowRelationsMatrix` → `RelationshipsMatrixDialog`).
- **Acceptance:** A filterable element × element grid from `rules.rs`; A unit test checks every cell against `relationships.xml`.

### 133 · Template gallery: built-in templates and "My Templates" · F · P3
- **Epic:** E6 · **Why:** `templates/wizard/NewModelFromTemplateWizardPage`, `dialog/TemplateManagerDialog`, `SaveModelAsTemplateToCollectionWizardPage`. Beam asks for a file every time.
- **Acceptance:** A gallery of Archi's bundled template plus templates kept in the browser, with categories; Save As Template can add to it; `tests/template.rs` unchanged.

### 134 · Open Exchange export: Dublin Core metadata · F · P3
- **Epic:** E3 · **Why:** `org.opengroup.archimate.xmlexchange/wizard/ExportToXMLPageMetadata` and `XMLModelExporter.writeMetadata`: 15 `dc` fields in a fixed order, with the namespace only when a field is set.
- **Acceptance:** The fields are in the export dialog; Output byte-identical to Archi's (`exchange_oef.rs`); Archi imports it (probe).

### 135 · Document report like Archi's Jasper report (DOCX/PDF) · F · P3
- **Epic:** E3 · **Why:** `com.archimatetool.jasperreports/JasperReportsExporter` writes the Customizable Report as HTML, PDF, DOCX, PPT, RTF or ODT. Story 33 covers only HTML and Markdown; this could be folded into it.
- **Acceptance:** DOCX and PDF with the report's chapters: model; views as images; elements per layer with documentation and properties; relationships; A title option; A snapshot test of the structure.

### 136 · jArchi priority C: type change, merge, duplicate, view references, rendering · F · P3
- **Epic:** E4 · **Why:** jArchi's `ArchimateElementProxy` `setType`, `merge` and `duplicate`, `DiagramModelProxy.createViewReference`, `DOM/Model.renderViewAs*` and `$.model.create`. `knowledge/jarchi-in-beam.md` §2.4 lists them as priority C, with no story.
- **Acceptance:** One oracle script per call in `tests/jarchi-oracle/`; Rendering returns Beam's PNG/SVG, documented as not pixel-identical; Depends on 97 and 90d.
