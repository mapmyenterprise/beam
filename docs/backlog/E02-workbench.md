# E2 · Workbench and user interface

**Goal:** a workbench that feels like Archi's (model tree, palette, properties, editor tabs) and is
comfortable in the browser: context menus everywhere, resizable panels, keyboard use, several
languages.

**Status:** done for one model at a time. Next: several models, models kept in the browser
(depends on E7), accessibility.

## Open

### 201 · The user interface, reworked · F · P1 · [ ]
- **Why:** the user on 2026-12-25: the interface has to get better. It grew feature by feature. A release of its own, 0.6.0, before branches and
  comments (0.7.0), which need much new interface and should build on it. Small annoyances can still go into 0.5.0.
- **First:** collect what bothers the user (to come). Seen so far: a full header with buttons of the same weight; nine tabs side by side at the
  bottom; an almost empty start that does not help newcomers; narrow windows (163); keyboard and screen readers not checked throughout (83).
- **Then:** two or three designs to look at before anything is built; the user chooses; built step by step, each step usable.
- **Acceptance:** whoever knows Archi still finds everything; the first view of a new model without help; English and German; light and dark.

### 193 · Bug: why something is refused cannot be read · Bug · P2 · [ ]
- **What happens:** Beam says why a change is not possible, and what to do next with a tool, in one line at the right of the view's
  toolbar (`#hint`). In a window 1,400 pixels wide only the first letters of it are left ("T…"). Found with 178, whose refusal is there.
- **Acceptance:** at every width the whole text can be read, in English and German, for as long as it matters; the view does not move
  when it comes and goes; screen readers hear it. The UI tests check that a refusal is visible as a whole, not only that it is in the page.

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

### 163 · The workbench in windows narrower than about 800 pixels · F · P3 · [ ]
- Found with story 28. The model tree (280 pixels) and the palette (196) keep their width, so in a window of 400 pixels
  nothing is left for the view and the tabs below it: they cannot be reached. The tabs themselves work at 400 pixels.
- **Acceptance:** in a narrow window tree and palette can be folded away, or are by themselves.

## Done

| # | Story | Proof |
|---|---|---|
| – | Search and filter in the model tree (name, documentation, properties, type, property key) | `workbench.spec.ts`, `properties_oracle.rs::search_and_inspect` |
| 1 | Resizable side panels (model tree, palette), sizes remembered | `workbench.spec.ts` |
| 2 | Context menu everywhere: the main functions plus what fits the spot (text fields keep the browser menu) | `workbench.spec.ts` |
| 26 | Element hints: Archi's 110 hint texts (MIT, with attribution) as palette tooltips and a Hints tab | `workbench.spec.ts` |
| 29 | UI languages: all texts from language files (English source, German complete), picker in the header, `web/tools/i18n-check.mjs`; ArchiMate terms stay English | `i18n.spec.ts`; contributor guide is part of 30 |
| 43 | Editor tabs like Archi's: several views as tabs, close, reorder, the Visualiser as an equal tab, split into two panes; model tree Expand / Collapse | `web/src/editor-tabs.ts`, `tabs.spec.ts`, `knowledge/archi-internals/workbench.md`. Ideas: 43b |
| 93 | Delete in the model tree acts on the open view, not the model | Tree Delete = Archi's `DeleteCommandHandler`: concepts, views, user folders in one step (`DeleteModelObjects`), Archi's question naming the views (in-app dialog); canvas Delete stays "from view". `tree_oracle.rs` (jArchi oracle `build-fixture-tree-delete.ajs`), `tree.spec.ts` |
| 103 | Model tree order and labels like Archi | Tree order and labels = Archi's `TreeModelViewer` (folders first, user folders and items by label with Java's collation, stable; "name (source - target)", default names; unused concepts italic, live). `archimate_core::tree`, `web/src/tree-model.ts`; oracle `build-fixture-tree-order.ajs` (Java's Collator) in `web/unit/tree-model.test.mjs`; `tree.spec.ts` |
| 102 | Model tree: multi-selection, cut/paste, keyboard | Several rows (Ctrl/Shift+click, Shift+arrows, Ctrl+A); drag onto a folder (all-or-nothing) and Cut/Paste (per object) in one step (`MoveItemsToFolder`, oracle `build-fixture-tree-move.ajs` in `tree_oracle.rs`); Delete takes the selection; arrows, Left/Right, Home/End, Enter opens views, F2. `web/src/tree-select.ts`, `web/src/tree-actions.ts`, `tree.spec.ts`. Drop of several rows on a view: story 98; Change Type: 97; Generate View: 116 |
| 150 | Bug: the header is cut off in narrow windows | 2026-12-23: header and view toolbar wrap; the width of the status text no longer depends on its content, so a message adds no row; notices open below the header. `narrow-window.spec.ts` (1024 pixels, English and German, local and shared) |
