# E2 · Workbench and user interface

**Goal:** a workbench that feels like Archi's (model tree, palette, properties, editor tabs) and is
comfortable in the browser: context menus everywhere, resizable panels, keyboard use, several
languages.

**Status:** done for one model at a time. Next: several models, models kept in the browser
(depends on E7), accessibility.

## Open

### 53 · Several models open at once · F · P2 · [ ]
- **Why:** Archi keeps several models in its tree; comparing and copying between models needs it.
- **Acceptance:** two models open in the tree; tabs of both; copy/paste between them; each has its
  own undo history and dirty state.
- **Depends on:** 48 (one session per model), 52 (models kept in the browser). Today about 33
  module variables in `main.ts` and the per-module singletons (tabs, analysis, visualiser,
  validator, inspector) assume one model (`docs/architecture/review-2026-10-16-web.md` §A).

### 83 · Accessibility · NF · P3 · [ ]
- **Why:** an open-source tool for organisations is often required to meet WCAG 2.2 AA (public
  sector).
- **Acceptance:** every function reachable by keyboard (tree, tabs, menus, dialogs, canvas
  selection and nudging); ARIA roles and labels on tree, tabs, menus and dialogs; contrast AA in
  both themes; an automated check (axe) in the UI tests.

### 43b · Editor tab ideas · F · P3 · [ ]
- ~~Keep open tabs across a reload~~ (done with 52, 2026-10-24; per model once 53 opens several); Ctrl+PageUp/PageDown between tabs (the
  browser takes these keys); more than two panes; maximise a pane by double-clicking its tab.
- **Parity audit 2026-12-22** (`docs/architecture/parity-audit-2026-12-22.md`): add Quick Switch (Ctrl+E) and Next/Previous View, as Archi has them.

### 93 · Delete in the model tree acts on the open view, not the model · Bug · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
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

### 102 · Model tree: multi-selection, cut/paste, keyboard · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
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

### 103 · Model tree order and labels like Archi · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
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

### 117 · Search and filter like Archi's search widget · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/views/tree/search/SearchWidget.createToolBar` filters by: Name, Documentation, Property Value, several property keys, Specializations; element types, Relations, Views; Show All Folders, Match Case, Regular Expression, Reset. The result is the filtered tree. Beam has one key, a layer scope, a lower-case substring and a flat list (`query.rs` `search`).
- **Acceptance:** Each option is tested in `query.rs` and Playwright; Results keep the folder path. An invalid regex shows a hint. Options are remembered.

### 118 · Outline: overview of the open view · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/OverviewOutlinePage` (GEF ScrollableThumbnail; `ED/actions/ShowOutlineViewHandler`). Large views are hard to navigate without it.
- **Acceptance:** A panel shows the active view scaled down, with the visible rectangle; Clicking or dragging in it scrolls the canvas; It follows edits, zoom and tab changes; Playwright.

### 128 · Model tree extras: drop a file to open, Visible Folders, Go Into, Link to View · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi's tree (`ED/views/tree/`) has: dropping a file to open it (`TreeModelViewerDragDropHandler.addFileObjects`); Visible Folders (`FolderFilterAction`); Go Into (`DrillDownAdapter`); Link to View (`actions/LinkToEditorAction`, `TreeSelectionSynchroniser`).
- **Acceptance:** A dropped `.archimate` opens, after asking about unsaved changes; Hidden folders are remembered; Go Into roots the tree at a folder; With Link on, the tree reveals the canvas selection; Playwright.

### 129 · Archi's diagram defaults in Settings · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi's preference pages in `ED/preferences/`: `DiagramFiguresPreferencePage`: figure per type; `DiagramAppearancePreferencePage`: size, word wrap, alignment, gradient; `FontsPreferencePage`; `ConnectionsARMPreferencePage`: relationships offered or hidden on nesting. Beam hard-codes Archi's defaults.
- **Acceptance:** each setting acts as in Archi; oracle on created figures (e.g. `type="1"`).

### 130 · Dark theme, following the system · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `com.archimatetool.editor.themes`, `ED/preferences/AppearancePreferencePage`. `style.css` has light tokens only.
- **Acceptance:** Light, Dark or System; Figures keep their model colours; Contrast AA (with 83); screenshots of both themes.

### 131 · Help: user guide and context help · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `com.archimatetool.help` (`toc.xml`, `help/Text/*.html`, `contexts.xml`, F1).
- **Acceptance:** A searchable guide adapted from Archi's MIT texts, with attribution; F1 or "?" opens the current panel's topic; Texts in the language files.

## Done

| # | Story | Proof |
|---|---|---|
| – | Search and filter in the model tree (name, documentation, properties, type, property key) | `workbench.spec.ts`, `properties_oracle.rs::search_and_inspect` |
| 1 | Resizable side panels (model tree, palette), sizes remembered | `workbench.spec.ts` |
| 2 | Context menu everywhere: the main functions plus what fits the spot (text fields keep the browser menu) | `workbench.spec.ts` |
| 26 | Element hints: Archi's 110 hint texts (MIT, with attribution) as palette tooltips and a Hints tab | `workbench.spec.ts` |
| 29 | UI languages: all texts from language files (English source, German complete), picker in the header, `web/tools/i18n-check.mjs`; ArchiMate terms stay English | `i18n.spec.ts`; contributor guide is part of 30 |
| 43 | Editor tabs like Archi's: several views as tabs, close, reorder, the Visualiser as an equal tab, split into two panes; model tree Expand / Collapse | `web/src/editor-tabs.ts`, `tabs.spec.ts`, `knowledge/archi-internals/workbench.md`. Ideas: 43b |
