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

## Done

| # | Story | Proof |
|---|---|---|
| – | Search and filter in the model tree (name, documentation, properties, type, property key) | `workbench.spec.ts`, `properties_oracle.rs::search_and_inspect` |
| 1 | Resizable side panels (model tree, palette), sizes remembered | `workbench.spec.ts` |
| 2 | Context menu everywhere: the main functions plus what fits the spot (text fields keep the browser menu) | `workbench.spec.ts` |
| 26 | Element hints: Archi's 110 hint texts (MIT, with attribution) as palette tooltips and a Hints tab | `workbench.spec.ts` |
| 29 | UI languages: all texts from language files (English source, German complete), picker in the header, `web/tools/i18n-check.mjs`; ArchiMate terms stay English | `i18n.spec.ts`; contributor guide is part of 30 |
| 43 | Editor tabs like Archi's: several views as tabs, close, reorder, the Visualiser as an equal tab, split into two panes; model tree Expand / Collapse | `web/src/editor-tabs.ts`, `tabs.spec.ts`, `knowledge/archi-internals/workbench.md`. Ideas: 43b |
