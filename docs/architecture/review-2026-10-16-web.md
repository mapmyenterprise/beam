# Beam web UI: architecture review

Branch `workbench-inspector-palette-search` at `e3f3e05`, 2026-10-16. Read only. Line numbers refer to
that commit. "Goals 1–5" are the five product goals in the brief: collaboration, public API/MCP,
history/branches, query languages, several models with autosave.

## Summary

The core is in good shape for the goals. All model state lives in Rust, every mutation goes through
`Editor` with invertible ops and one undo stack, and errors are typed. The UI is a working
single-document app. It is held together by one 2,626-line module that keeps about 33 module-level
variables and re-reads the whole model after every change. There is already one funnel, `edit()`
(`main.ts:877`), but it takes **closures, not data**. Six other paths mutate the model without it.
Scripts and imports come back as **whole-model replacements**. So the UI has no serialisable
command it could send to a server, rebase or record in a history. That gap is the main thing to close
before collaboration or API work, and it can be closed step by step.

## A. State

**Source of truth.** The Rust `Editor` inside the WASM `ArchiModel` (`lib.rs:123-126`) holds the
model, the undo/redo stacks, the save point and the id generator (`edit.rs:730-737`). JS holds only a
handle, `let model: ArchiModel | null` (`main.ts:149`). This is correct and matches CLAUDE.md
("keep the model on the Rust side").

**UI state: module-level `let`s in `main.ts`** (about 33):
- Document: `model`, `modelId`, `fileName` (149-151), `imageUrls` (180), `issues`, `invalid` (154-155),
  `propertyKeys` (797), `greyed` (222), `viewNames`, `firstViewId` (454-455).
- Editor/view: `viewId`, `view` (152-153), `selection`, `inspected`, `tool`, `drag` (156-160), `zoom`
  (1043), `pane`, `liveKey`, `tabsStarted` (450-457), `analysisStart`, `keepAnalysisStart` (634-635).
- Interaction: `clip`, `pasteCount` (989-991), `pan`, `spaceDown` (1216-1217), `lastClick`,
  `clickSelect` (1366-1368), `previewFrame` (1777), `dragGuides`, `dragGaps` (1922-1923), `wheelDelta`
  (2247).
- Preferences: `canvasSettings` (1057).

Other modules are singletons as well. `editor-tabs.ts:56-66` holds `panes`, `current` and `host`;
`analysis.ts:40-48` holds pinned/expanded/depth/filters; `validator.ts:26-27`; `inspector.ts:47,110-111`;
`visualiser.ts` holds `s`, `limits`, `result`, `focus`, `back` and `fixed`; `menu.ts:18`. All of them
assume one open model. `openModel` resets the validator and the visualiser (`main.ts:2487-2488`) but
not the analysis state.

**Copies of model data in JS**, all rebuilt by `refresh()` (`main.ts:355-391`):
1. `view: RenderView`, the open view's full geometry, fetched again on *every* `draw()` (`main.ts:211`),
   including on selection changes.
2. `issues`/`invalid` from `validate()` (359-360).
3. The model tree DOM, rebuilt completely (`367-378`), plus `viewNames` filled while building it (332).
   The DOM also serves as a **data source**: the ARM dialog reads an element's name from the tree
   (`main.ts:2144`), and the sidebar menu parses names out of row text (`1636-1638`).
4. Search results DOM (`runSearch`, 814-849), `propertyKeys` (802-808), `greyed` (232).
5. Inspector DOM, whose handler closures capture `info.id` and **property indices** (`415-436`).
6. The mirror picture of the inactive pane (`drawMirror`, 552-582) and the per-tab `selection` in
   `ViewTab` (`editor-tabs.ts:11-20`).
7. Visualiser `result` and pinned positions, recomputed on refresh while the tab is shown
   (`main.ts:386` → `visualiser.ts:608`).
8. `imageUrls` blob cache, built **only** in `openModel` (`main.ts:2490`). After a whole-model
   replacement or its undo, this cache is stale.
9. The jArchi worker gets a full XML copy for each run (section B).

`refresh()` runs after every successful `edit()` (`882`), undo/redo (`2271`, `2279`), imports
(`exchange.ts:198,256`), script results (`main.ts:2573`) and Generate View (`2558`). One edit causes
about 10 WASM calls that each serialise O(model) or O(view) data: `summary`, `validate`, `tree`,
`renderView` (twice with a split), `propertyKeys`, `search`, `inspect`, analysis, `visualise`, and
`history` (twice).

## B. Edit path

**Funnel.** `edit(fn)` (`main.ts:877-888`) runs a closure against `ArchiModel`. On success it clears the
hint and calls `refresh()`. On failure it turns the error into a hint via `describeError`
(`860-874`), which parses the JSON in `Error.message` (`lib.rs:28-33`). It is used 44 times in
`main.ts` and calls about 38 distinct mutators: `rename`, `setDocumentation`, `setPurpose`,
`setNoteText`, `add/remove/move Property`, `setPropertyKey/Value`, `setViewpoint`, `setAppearance`,
`setFeature`, `moveToFolder`, `createFolder/View/Concept/Element/Note/Group/Connection/PlainConnection`,
`addToView`, `paste`, `nest`, `setBounds`, `align`, `matchSize`, `distribute`, `defaultSize`, `reorder`,
`reconnect`, `create/move/delete/clearBendpoint(s)`, `deleteFromView`, `deleteFromModel`, `deleteView`,
`deleteFolder`.

**Paths that bypass `edit()`.** All of them still go through the Rust `Editor`; nothing bypasses the
undo stack.
| Path | Where | What reaches the Editor |
|---|---|---|
| Undo / redo | `main.ts:2268-2282` | `Editor::undo/redo` |
| jArchi script result | `main.ts:2571-2574` | `replaceWithXml` → `Op::ReplaceModel` (`lib.rs:287-292`, `edit.rs:1233-1237`) |
| CSV into model, merge | `exchange.ts:197`, `:255` | `import_csv` / `import_model` → `ReplaceModel` (`edit.rs:1215-1230`) |
| Generate View | `visualiser.ts:883` | one `InsertItem` (`edit/structure.rs:61-67`) |
| Open, new, template, OEF, CSV as new model | `main.ts:2383,2409,2477`, `exchange.ts:179,211` | a new `ArchiModel` replaces the handle (`openModel`, 2485) |

**Atomicity gaps.** `labelExpression` and `nameVisible` for a multi-selection loop over `setFeature`
inside one `edit()` (`main.ts:419-420`). The result is N undo steps (`edit/structure.rs:223-226`) and a
partial change if one call fails. `setAppearance` already takes a list of ids (`lib.rs:847`).

**`edit()` return value.** `edit()` returns `undefined` both for "void success" and for failure. The
check `err === undefined && hint.textContent?.startsWith("cannot nest")` (`main.ts:51`) can never
work: the hint holds the translated "That object cannot be connected here" (`main.ts:869`). As a
result the intended "Can only move within the same top-level folder" message is never shown.

**jArchi worker.** Each run:
1. Sends `model.toXml()` (`console.ts:103`, `main.ts:2570`).
2. Starts a fresh WASM instance and parses the XML (`worker.ts:24-28`).
3. Runs the runtime against the narrow `ScriptModel` interface (`runtime.ts:27-52`). Every write
   invalidates the full `snapshot()` cache (`runtime.ts:105-121`).
4. Posts back `toXml()` if the history is non-empty (`worker.ts:36-37`).
5. The main thread commits that XML as one `ReplaceModel` step labelled "Script".

Consequences:
- **Images are lost.** `Model.images` is `#[serde(skip)]` and not part of the XML (`model.rs:35-38`).
  `replace_with_xml` builds a model without images, `replace_with` sees it as different, and the
  images disappear from the open model. The blob cache keeps showing them until **Save** writes a
  file without them (`archive.rs:60`). Undo restores them.
- **Lost update.** The user can keep editing while a script runs. The result overwrites those edits
  (only undo brings them back).
- **No detail.** History and sync see one opaque whole-model swap. Each such step also keeps a full
  model copy on the undo stack.

**Undo/redo.** Undo and redo are reachable from the buttons (`2588-2589`), Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z
(`2202-2207`, also from the Visualiser pane, `2172`) and the context menu (`1425-1426`). Labels come
from Rust (`Editor::history`, `edit.rs:748-754`) as English strings, translated with `t(h.undo)`
(`main.ts:245`). The single global stack is used in only four places, so it is easy to redirect
later to per-user undo.

## C. Coupling and modularity

**`main.ts` is a god module.** Its responsibilities, by line range:
- DTO mirrors: 21-113
- DOM refs and global state: 131-160
- Draw and viewpoint: 173-250
- Tree, problems and refresh: 252-391, 592-617
- Inspector wiring and appearance: 393-441, 697-769
- Tab host: 443-590
- Bottom tabs, analysis, validator: 620-696
- Search: 795-856
- Edit helpers: 858-930
- Image export dialog: 932-981
- Clipboard: 983-1028
- Zoom, grid and settings: 1039-1145
- Arrange: 1147-1213
- ARM dialog and creation: 1219-1334
- Connect menu: 1370-1409
- File menus and About: 1411-1456
- Table/settings hosts: 1458-1537
- Context menus: 1539-1693
- Pointer interaction, snapping, hit tests: 1695-2099
- Drag and drop: 2118-2150
- Keyboard and wheel: 2152-2266
- Panel layout: 2284-2354
- Load, save, templates: 2356-2508
- Bootstrap: 2510-2626

DOM lookups (`133-147`, `458-459`, `798-800`) and about 15 event listeners (`1540-2266`) run when the
module is imported.

**There is also a good foundation.** The import graph is a tree rooted at `main.ts` with no cycles.
Leaf modules receive host interfaces: `TabsHost` (`editor-tabs.ts:37`), `VisualiserHost`/`VisualiserModel`
(`visualiser.ts:68-91`), `ExchangeHost` (`exchange.ts:16`), `TableExportHost` (`table-export.ts:20`),
`ScriptHost` (`console.ts:8`), `InspectorHandlers` (`inspector.ts:77`), `AnalysisModel` (`analysis.ts:24`)
and `ScriptModel` (`runtime.ts:27`). These narrow `*Model` interfaces are exactly where a session or
sync proxy can be inserted. Only `main.ts` uses global element ids (about 50 from `index.html`). The
other modules get their roots passed in and append only dialogs and menus to `document.body`.

**How hard each extension is today:**
- **(i) A sync layer between UI and model: medium.** The insertion point exists (`edit()` plus
  `host.model()`), but closures cannot be serialised, six paths bypass the funnel, and the UI assumes
  only it changes the model. The many `nodeById(id)!` assertions (`main.ts:1207,1291,1947,2087,2094`)
  throw if a remote op deletes something during a drag. With commands as data and a change event,
  this becomes mechanical.
- **(ii) Two models at once: hard (L).** It needs the ~33 globals plus the per-module singletons
  (tabs, analysis, visualiser, validator, inspector) to move into a per-document state object. The
  DECISIONS entry "Editor tabs" already says the canvas holds one view's state in module variables.
- **(iii) Headless: the core is ready, the UI is not.** `archimate-core` is pure Rust, and
  `jarchi/runtime.ts` and `notation/` are DOM-free. `main.ts` cannot be imported without a DOM. The
  public API and MCP server should therefore sit on the Rust `Editor` (concept §3: `crates/beam-server`)
  and share the `Command` type with the UI, not reuse UI code. The intent logic in the UI is thin
  (relative coordinates, the ARM choice, paste offsets) and mostly belongs in commands anyway.

## D. Persistence in the browser

**localStorage only.** There is no sessionStorage, no IndexedDB and no service worker. The 10 keys:

| Key | Content | Where |
|---|---|---|
| `beam.lang` | UI language | `i18n.ts:11` |
| `beam.canvas` | grid size and visibility, snap to grid/guides/spacing | `main.ts:1054` |
| `beam.layout` | panel sizes (CSS variables) | `main.ts:2286` |
| `beam.editorSplit` | split orientation and ratio | `editor-tabs.ts:54` |
| `beam.visualiser` | `VisSettings` | `visualiser.ts:96` |
| `beam.visualiserPresets` | presets | `visualiser.ts:97` |
| `beam.visualiserLimits` | size limit | `visualiser.ts:127` |
| `beam.visualiserFilterOpen` | filter panel open | `visualiser.ts:492` |
| `beam.exportProfiles` | table export profiles | `table-export.ts:85` |
| `beam.exportLast` | last export choice | `table-export.ts:86` |

Stored values carry no version. They are merged over defaults, which tolerates added fields but not
renamed or retyped ones. `beamFormat` 1 exists only on exported files: visualiser presets
(`visualiser.ts:146-162`) and export profiles (`table-export.ts:118-152`). Every key repeats its own
try/catch read/write helpers (four copies).

**Files.**
- Open: the file input → `fromBytes`, which handles XML or ZIP (`main.ts:2383-2393, 2530-2535`).
  Other sources are the bundled sample (`main.ts:2`), New (`2477`), Template (`2409`), OEF and CSV
  (`exchange.ts`).
- Save always downloads a blob (`main.ts:2359-2373`) and calls `markSaved()` without knowing whether
  the user kept the file. "Model into this Model (merge)" reads the file as text (`exchange.ts:255`),
  so a ZIP-format `.archimate` cannot be merged.

**Lost on reload:** the model with all unsaved edits (only a `beforeunload` prompt, `2620-2622`),
undo history, tabs and split content, selection, zoom and scroll, clipboard, script console code and
files, and analysis and visualiser navigation. Switching the language reloads the page and drops the
model as well (`i18n.ts:33-41`). There is also no Rust panic hook (`archimate-wasm/Cargo.toml`). A
panic shows up as "unreachable" in the hint line, can leave the `ArchiModel` unusable, and there is no
autosave to fall back on.

## E. Performance hot spots (~50k objects)

1. **Tree rebuild per edit.** `tree()` serialises every folder and concept (`lib.rs:470-488`). The UI
   then builds one row with an **inline SVG icon per concept** (`palette.ts:30`) and calls
   `fitIcons`, which runs `getBBox()` on every icon (`palette.ts:52-66`). That forces layout per row.
   At 50k rows this alone is likely seconds per edit.
2. **`refresh()` is all-or-nothing:**
   - `validate()` builds a name map of all elements and checks all relationships (`lib.rs:516-529`)
   - `propertyKeys()` scans all properties
   - `search()` runs again if a filter is active
   - the Visualiser recomputes and redraws when shown, even in the other pane (`main.ts:386`)
   - the mirror pane is rendered again
3. **Selection is not cheap.** `select()` → `draw()` fetches `renderView` and rebuilds the SVG from
   scratch (`main.ts:209-219, 771-775`) even though the model did not change.
4. **Drag preview.** Each animation frame fetches `renderViewPreview` for the whole view and rebuilds
   the whole SVG (`main.ts:1831-1841`).
5. **`revealObject`** renders *every* view to find one diagram object (`main.ts:678-687`).
6. **Scripts** cost four full XML serialisations per run. The runtime's `snapshot()` cache is dropped
   after every write (`runtime.ts:105-121`), so a write/read loop over n objects costs O(n²).
7. **Memory.** Each `ReplaceModel` step keeps a full model copy on the undo stack (`edit.rs:585-587`).
   WASM linear memory never shrinks.

## F. Testability and quality

- **TypeScript.** `strict`, `noUnusedLocals` and `noUnusedParameters` are on (`web/tsconfig.json`).
  The WASM boundary is untyped, though: `renderView(): any`, `inspect(): any`, `tree(): any`
  (`pkg/archimate.d.ts:145,227,315`). `main.ts` therefore has 59 `as X` casts onto hand-written mirrors
  (`TreeNode` 21, `Summary` 55, `Issue` 64, `History` 72, `Created` 78, `Hit` 83, `NestOption` 93,
  `RenderView` `render.ts:59`, `Inspection` `inspector.ts:19`). Rust/TS drift is not caught at
  compile time.
- **Lint and CI.** There is no ESLint, Prettier or Biome, and no CI workflow in the repo. Floating
  promises (`void …`) are common, and nothing checks them.
- **Test shape.** The Rust core is oracle-tested and strong. The web side has only Playwright
  (22 specs, 104 tests per HANDOFF) and no unit tests. The DOM-free `jarchi/runtime.ts` (880 lines)
  is tested only through the browser (`scripts.spec.ts:92`, 8 oracle scripts).
- **Error handling.** Errors travel as JSON inside `Error.message` and are parsed back. `edit()`
  catches everything, programming errors and panics included, and shows it in the hint line. Ids go
  unescaped into `querySelector` (`main.ts:341,347,615,786,2144`), so an id containing a quote
  throws.
- **Dead or wrong code:**
  - `main.ts:51` never matches (section B).
  - `void scripts` (`2587`): the returned `open`/`run` API is unused.
  - An orphan doc comment sits at `1980`.
  - `tableHost.refresh` calls `updateButtons()` twice (`1463-1466`).
  - `$<HTMLInputElement>("scripts")` is mistyped (`2584`).
  - Strings not wrapped in `t()`: `main.ts:806,830,2114`, the dialog titles at `exchange.ts:182,199,245`,
    and `console.ts:24-29,105,138`.

## G. Recommendations

None of these is a rewrite. Each step keeps the 104 UI tests green and can land in its own commit.

### P1: before collaboration or API work

| # | What | Unblocks | Size | Risk |
|---|---|---|---|---|
| 1 | **Commands as data, end to end** (collab P0). A `Command` enum (serde) in core mirroring the `Editor` API, `Editor::execute`, and `ArchiModel.execute(cmd) → { result, version }`. In TS, `edit(fn)` becomes `dispatch(cmd)`; migrate the 44 call sites (mechanical). Design rules: list-taking commands so one gesture is one step (fixes `main.ts:419-420`); creates carry explicit, client-generated ids so replays are deterministic; property commands name the old key/value, not just the index (concept §3.5). | 1, 2, 3 | M | Low: Rust JSON round-trip test per command, e2e unchanged |
| 2 | **One mutation funnel with change events.** A `ModelSession` (TS, no DOM) owns `ArchiModel`, file name, image URLs and the version. It offers `dispatch`, `undo`, `redo`, `replace` and `subscribe(ChangeSet)`. Route the six bypasses (undo/redo, scripts, CSV and merge imports, Generate View, open/new) through it. Start with a coarse `ChangeSet` (`{ all: true }`) so `refresh()` is just a subscriber, then let core report touched ids and kinds. A remote op later enters through the same event. | 1, 2, 5 | M | Low |
| 3 | **Script results as commands, not XML.** First, the **bug fix** (S): keep `images` in `replace_with_xml` and rebuild `imageUrls` after any replacement or undo. Then wrap `ScriptModel` in a recording proxy (the interface already lists every write, `runtime.ts:27-52`), post `{ commands, baseVersion }` back, and replay them as one transaction. If the version moved during the run, the replay is a rebase, exactly the collab case. | 1, 2, 3 | S + M | Medium: the oracle scripts in `scripts.spec.ts` guard it |
| 4 | **Typed boundary and failure handling.** Generate TS types from Rust (`tsify` or `ts-rs`) for `Command`, `EditError`, `ChangeSet`, `RenderView` and `Inspection`. `dispatch` returns `{ ok: true, value } \| { ok: false, error }` (fixes `main.ts:51`). Add `console_error_panic_hook` and treat a panic as fatal: stop editing and offer the last autosave. | 1, 2 | S–M | Low |
| 5 | **Headless test harness.** Vitest in Node with the WASM package (`initSync`) for `ModelSession`, the command builders and the jArchi runtime. This is where the sync client gets unit tests. | 1, 2 | S | Low |

### P2: soon

- **Split `main.ts` along the seams above** (M–L, low risk): `canvas/` (pointer, snap, zoom, preview,
  ~1,100 lines), `tree.ts`, `menus.ts`, `files.ts`, `keyboard.ts` and `layout.ts`. Each takes an
  `AppContext` with the session and document state instead of globals. Move one module per commit.
- **`DocumentState` per open model** (L): view, selection, inspected, zoom, tool and tabs, plus the
  analysis, visualiser and validator state, all keyed by document. This is a prerequisite for several
  models (goal 5).
- **Autosave and a model library in IndexedDB** (M): `toBytes()` plus file name, open tabs and later
  the op log, in an envelope with `beamFormat`. Restore after a reload or panic. Goal 5, and the safety
  net that is missing today.
- **Incremental refresh** (M, medium risk):
  - drive it from the `ChangeSet`
  - build folder contents only when a folder opens
  - cache one icon per type instead of `getBBox` per row
  - run `validate`/`propertyKeys` only when relevant
  - redraw on selection without fetching `renderView` again
  - recompute the Visualiser only when it is the active tab
- **Core `diff(old, new) → Vec<Op>`** (M–L): turns CSV import, merge and future imports into
  fine-grained ops instead of `ReplaceModel`. This gives per-object history (goal 3) and is the engine
  for "import with conflict review". Property test: `apply(diff(a, b), a) == b`, with the round-trip
  XML compare.
- **ESLint** (typescript-eslint, `no-floating-promises`) and **CI** (cargo test, tsc, i18n-check,
  Playwright) (S).
- **A core lookup "view of diagram object"** in place of `revealObject`'s render-all (S).

### P3: later

- Keyed SVG patching for the canvas, with a drag preview that moves only the dragged groups and
  reroutes the affected connections (L).
- Incremental `snapshot` for the jArchi runtime: changed objects since a version (M).
- Move `ArchiModel` into a worker, only if measurements at 50k objects still show main-thread stalls
  after the P2 work (L).
- A `prefs.ts` with versioned localStorage entries, replacing the four helper copies (S).
- `CSS.escape` for ids in selectors, and the leftover i18n strings (S).
- Real "Save" back to the opened file via the File System Access API where available (S–M).
- For goal 4 (graph query, SQL): run both in the core over `tables.rs`/`analysis.rs`, and give the UI
  a bottom-tab module with a host interface, as `analysis.ts` has. Results that select across views
  need a document-level selection of concept ids beside the view-level figure selection (part of
  `DocumentState`).
