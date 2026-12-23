# E4 · Scripting and automation

**Goal:** jArchi scripts run in Beam with the same result as in Archi, so existing scripts keep
working; later, extensions (plugins) build on the same runtime.

## Open

### 64 · jArchi API, priority B · F · P3 · [ ]
- Notes and groups, specializations, re-pointing relationship ends from scripts, fonts, bendpoints.
  Each with an oracle script in `tests/jarchi-oracle/` run in real Archi (jarchi-specialist).

### 36 · Plugins / extensions · F · P3 · [?]
- How others extend Beam (new exporters, validators, panels, notations), building on the jArchi
  runtime (9) and the versioned formats (34). Raised 2026-10-14; undecided. To decide together with
  the public API (65), since an extension and an API client need the same command layer.

### 120 · Script library: kept scripts, Scripts context menu, shortcut keys · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** jArchi's Scripts Manager (`JA/views/scripts/ScriptsFileViewer`, `RunScriptAction`, `MarkFolderHiddenAction`) keeps scripts, lists them in context menus and gives each a shortcut. Beam forgets scripts on reload (`jarchi/console.ts` keeps them in memory).
- **Acceptance:** Scripts and folders are kept in IndexedDB; A "Scripts ▸" submenu in the tree and canvas menus runs a script on the selection; A shortcut per script; New Script; Playwright.

### 121 · Files written by scripts with `$.fs.writeFile` are lost · Bug · P1 · [x] 2026-12-23
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** jArchi writes a real file (`JA/dom/jarchi/FS.writeFile`). Beam puts it into `opts.files` (`web/src/jarchi/runtime.ts`), a copy that `worker.ts` never posts back. Report and CSV scripts silently produce nothing. Verified.
- **Acceptance:** The files are offered for download after the run (several as a ZIP) and named in the console; `encoding "BASE64"` writes binary; A test in `scripts.spec.ts`.

### 122 · jArchi dialogs (`window.*`) and `require()` · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** jArchi's `js/init.js` defines `window.alert/confirm/prompt/promptSelection/promptOpenFile/promptSaveFile/promptOpenDirectory`, and `JSProvider.createScriptEngine` adds CommonJS `require`. Many community scripts use them. Beam has no `window` global, only `load()`.
- **Acceptance:** A modal in the page while the worker waits; `require('./x.js')` resolves against the script folder; An oracle script with fixed answers prints what Archi prints.

### 136 · jArchi priority C: type change, merge, duplicate, view references, rendering · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** jArchi's `ArchimateElementProxy` `setType`, `merge` and `duplicate`, `DiagramModelProxy.createViewReference`, `DOM/Model.renderViewAs*` and `$.model.create`. `knowledge/jarchi-in-beam.md` §2.4 lists them as priority C, with no story.
- **Acceptance:** One oracle script per call in `tests/jarchi-oracle/`; Rendering returns Beam's PNG/SVG, documented as not pixel-identical; Depends on 97 and 90d.

### 152 · jArchi: label and line settings of connections in scripts · F · P3 · [ ]
- Found with story 105 (2026-12-23).
- **Why:** jArchi reads and sets `labelVisible`, `textPosition`, `textAlignment` and `style` on connections
  (`DiagramModelConnectionProxy`); in Beam's script runtime (`web/src/jarchi/runtime.ts`) `textPosition` and
  `textAlignment` answer for figures only and the other two do not exist.
- **Acceptance:** the four attributes behave as in jArchi, values out of range included (oracle script).

## Done

| # | Story | Proof |
|---|---|---|
| 9 | jArchi scripts in the browser against the open model (`$()`, `model`, `console`, `.prop()`, create/delete elements, relationships, views; `view.viewpoint`, `labelExpression`) | `scripts.spec.ts`: the oracle scripts in `tests/jarchi-oracle/` give the same output and saved model as real Archi. Open part: 64 |
| 10 | Script console: open or paste a script, run, see console output, undo the whole run as one step | `scripts.spec.ts` |

Note: a script run returns the whole model as XML today; that hides the details of the run from
history and sync (50). The images it used to lose are kept since bug 44 was fixed.
