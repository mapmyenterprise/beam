# Proven jArchi patterns

Reusable, tested building blocks. Every pattern that proves itself in a headless test
goes here (with a short note on which engine it was tested against).

## Template for a new entry
```
## <Title>
**Purpose:** …
**Engine tested:** Nashorn / GraalJS / both
**Status:** YYYY-MM-DD

​```js
// code
​```
**Notes:** …
```

---

## Headless-safe logging header
**Purpose:** Reproducible run header + early model check.
**Engine tested:** —
**Status:** 2026-06-16
```js
console.clear();
console.log("=== " + (__FILE__ || "script") + " ===");
if (!model) { console.error("FEHLER: kein Modell (--loadModel fehlt)"); }
else { console.log("Modell '" + model.name + "': " +
       $("element").size() + " Elemente, " + $("relationship").size() + " Relationen"); }
```

## `concept()` – diagram object → model concept (THE standard helper)
**Purpose:** Whether an object from `selection` is a canvas object or a model concept, always
get the model concept. Appears in practically every selection-based script.
**Engine tested:** both (production code)
**Status:** 2026-06-16
```js
function concept(o) { return (o && o.concept) ? o.concept : o; }
// Usage:
$(selection).each(function(o) { doStuff(concept(o)); });
```

## Collect, then delete (never delete during iteration)
**Status:** 2026-06-16
```js
var toDelete = $("#null");                 // empty collection
coll.each(function(o) { toDelete.add(concept(o)); });
toDelete.each(function(e) { e.delete(); }); // second loop
```

## Changing bounds (assign the snapshot back)
**Status:** 2026-06-16
```js
var b = obj.bounds;            // copy!
b.x *= 2; b.y *= 2; b.width *= 2; b.height *= 2;
obj.bounds = b;                // write it back, otherwise it has no effect
obj.fontSize *= 2;
```

## Visual nesting in a view (child in parent)
**Purpose:** Force real hierarchical nesting on the canvas.
**Status:** 2026-06-16
```js
var parentDO = view.add(parentEl, x, y, w, h);
// Coordinates are RELATIVE to the top left corner of the parent:
var childDO  = parentDO.add(childEl, relX, relY, w, h);   // VERIFIED (not .children().add!)
```

## CSV escaping (semicolon, UTF-8 BOM)
**Status:** 2026-06-16
```js
function esc(v){ var t = (v==null?"":String(v)).replace(/"/g,'""').replace(/\r?\n/g,' '); return '"'+t+'"'; }
var csv = "﻿" + rows.map(function(r){ return r.map(esc).join(";"); }).join("\r\n");
$.fs.writeFile(path, csv);
```

## Excel bridge via PowerShell (no openpyxl in jArchi)
**Purpose:** Write/read XLSX by having jArchi generate a .ps1 and call PowerShell + Excel COM via
`ProcessBuilder` (CSV ↔ XLSX). **Headless caution:** works only with Excel installed and is
Windows-specific.
**Notes:**
- When starting a process, **read stdout/stderr** before calling `process.waitFor()` —
  otherwise it deadlocks as soon as the buffer is full.
- Check the `.ps1` beforehand with `[System.Management.Automation.Language.Parser]::ParseFile(...)`
  (see error-log 2026-09-16).
- Numbers that Excel formats as dates come back as an OADate serial number/ISO date —
  for the conversion back see error-log 2026-09-08.
**Status:** 2026-06-16

## Safe abort
**Status:** 2026-06-16
```js
if (badCondition) { console.error("Grund"); exit(); }   // NEVER use throw to abort!
```

## Rule-based styling (design by type/specialization/property)
**Purpose:** Colour elements by type/specialization (model-wide) or by property value (heatmap per
view). All appearance properties are settable (see api-cheatsheet "Style/Appearance").
**Engine tested:** both, headless against a test model, verified by save → reload. **Status:** 2026-06-19
```js
// 1) Style ONLY via objectRefs() (find("element") is a no-op except fillColor):
$(el).objectRefs().each(function(ref){ ref.fillColor=c; ref.lineColor=l; ref.fontColor=t; });
// 2) Styling is per diagram object/view -> for "one view": filter objectRefs by view object ID
var ids={}; $(view).find("element").each(function(d){ if(d.concept) ids[d.id]=true; });
$(concept).objectRefs().each(function(ref){ if(ids[ref.id]) ref.fillColor=c; });
// 3) Auto-contrast font: luminance(fill)<140 ? "#ffffff" : "#000000"
// 4) Heatmap: t=(v-min)/(max-min); 3-stop mix(low,mid,high) by linear interpolation
```
**Note:** Keep the rules as maps `TYPE_STYLES`/`SPEC_STYLES` (specialization overrides type). Do not
force `model.save()`: the user checks in the GUI and saves themselves (CONFIG.save for headless).
With many elements, do NOT call `objectRefs()` per element; build an index once
(error-log 2026-09-17).

## Model-wide colour scheme by layer/aspect + relationship line style
**Purpose:** Apply one binding ArchiMate colour scheme (layers × aspect groups) model-wide;
relationships in a single grey + line style/width by type; optional heatmap mode by property.
**Engine tested:** GraalJS, headless against a test model (534 elements, 627 relationships),
verified by save → reload + Archi re-save.
**Status:** 2026-08-31
```js
// Build type -> {fillColor,lineColor} from one ASPECTS list (single source, DRY).
// Elements: style only via objectRefs(); fontColor fixed dark (#1e1e1c).
// Relationships: lineColor + lineWidth via objectRefs(); NOT lineStyle (no-op) -> XML patch.
// After model.save(): patchArchimateXml(model.getPath(), connLineStyleById)
//   - <feature name="lineStyle" value="1|2"/> per <sourceConnection>
//   - <feature name="deriveElementLineColor" value="false"/> per <child DiagramObject lineColor=…>
```
**Notes:** `model.getPath()`/`model.path` return the path headless as well. Keep XML patches
idempotent (replace the directly following old feature; remove stray `value="true"`).
Archi deduplicates duplicate features of the same name when saving.

## Archi `.archimate` style XML — designing directly without jArchi
**Purpose:** Style the `.archimate` file directly in XML (e.g. to set `deriveElementLineColor`,
which jArchi 1.11.0 cannot do). **Status:** 2026-06-19, verified via Python+lxml + jArchi read-back
(round trip of all 15 fields OK).

Encoding on `<child xsi:type="archimate:DiagramObject" archimateElement="id-…">`:
```
Attributes: fillColor, lineColor, fontColor, lineWidth, textAlignment, textPosition,
            alpha(=opacity), type(=figureType), font(=SWT FontData string)
<feature>:  gradient, lineAlpha(=outlineOpacity), lineStyle, iconColor, deriveElementLineColor
Concept:    <element xsi:type="archimate:Capability" id=".." profiles="id-..">  (PascalCase type)
Profile:    <profile name="My-Application" id="id-.." conceptType="ApplicationComponent"/>  (model root)
```
**Pitfalls:**
- `deriveElementLineColor` defaults to `true` → without `<feature name="deriveElementLineColor" value="false"/>`
  any `lineColor` that is set stays invisible (Archi derives it from the fill colour).
- **Font string:** on Windows the **LOGFONT weight** (`lfWeight` 700/400) decides bold,
  NOT the SWT style code at index 3. When rewriting, change both, otherwise jArchi reads "normal".
  Format: `1|Name|Size.0|StyleCode|WINDOWS|1|lfHeight|0|0|0|lfWeight|lfItalic|0|0|0|3|2|1|34|Name`.
- Type mapping: XML PascalCase (`ApplicationComponent`) ↔ jArchi kebab case (`application-component`).

## Multi-field input dialog (SWT form instead of 5× window.prompt)
**Purpose:** Ask for several values (text + numbers) in ONE popup, with validation. jArchi has no
API for this (`window.prompt` handles only one field) → build the SWT shell yourself.
**Engine tested:** GraalJS (skipDialog path headless); the dialog path is GUI-only, not testable headless.
**Status:** 2026-08-31
```js
var SWT=Java.type("org.eclipse.swt.SWT"), Display=Java.type("org.eclipse.swt.widgets.Display");
var Shell=Java.type("org.eclipse.swt.widgets.Shell"), Text=Java.type("org.eclipse.swt.widgets.Text");
if (!hasGui()) { /* headless: use defaults, NO dialog */ }
var display = Display.getCurrent();               // WARNING: NOT null headless! (see below)
var shell = new Shell(display.getActiveShell(), SWT.DIALOG_TRIM | SWT.APPLICATION_MODAL);
shell.setLayout(new (Java.type("org.eclipse.swt.layout.GridLayout"))(2, false));
// ... label + text per field; OK/Cancel buttons ...
btn.addListener(SWT.Selection, function(){ /* collect + validate */ result = {...}; shell.close(); });
shell.pack(); shell.open();
while (!shell.isDisposed()) { if (!display.readAndDispatch()) display.sleep(); }
```
**Notes:**
- ⚠️ **CORRECTION 2026-09-07:** `Display.getCurrent()` returns a real display headless, **NOT `null`**.
  The guard `if (!Display.getCurrent())` never triggers, the dialog really opens headless and
  blocks (measured: 18.5 s until it returns). Detect headless like this instead:
  ```js
  function hasGui() {
      try { return !!Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning(); } catch (e) {}
      try {
          var app = java.lang.System.getProperty("eclipse.application");
          if (app && String(app).indexOf("commandline") >= 0) return false;
      } catch (e2) {}
      return (typeof shell !== "undefined");   // the jArchi global 'shell' exists only in the GUI
  }
  ```
  See error-log 2026-09-07. An explicit `CONFIG.skipDialog` is still useful in addition
  (to skip the dialog in the GUI too).
- Integer fields: an `SWT.Verify` listener allows only `^-?\d*$`; do the hard check + range at OK.
- Float→int: `shell.setLocation(Math.round(x), Math.round(y))` (GraalJS otherwise throws "lossy").
- Pass the listener as a plain JS function to `addListener(SWT.Selection, fn)` (a listener is a functional interface).
- `finally { if (!shell.isDisposed()) shell.dispose(); }` — always clean up the window.

## Recursion over model relationships WITH visited guard
**Purpose:** Traverse hierarchies (e.g. composition) without running forever on cycles/self-loops.
Real models contain such constructs (self-loops over composition are valid in ArchiMate and occur
deliberately, e.g. on meta elements). Without a guard → StackOverflow (swallowed silently headless!).
**Status:** 2026-06-16 — proven via `tests/probe-composition-cycles.ajs` and
`tests/probe-guarded-traversal.ajs` against `tests/models/broken-test.archimate`
```js
var visited = {};
function walk(el, level) {
  if (visited[el.id]) return;          // cycle/double-visit guard
  visited[el.id] = true;
  el.prop("Level", String(level));     // (Number -> String!)
  $(el).outRels("composition-relationship").each(function(rel) {
    var c = rel.target;
    if (c && c.type === "capability") walk(c, level + 1);
  });
}
```
**Note:** If the guard per root is not enough (DAG with multiple paths), choose deliberately between
visited per run and per root; if the algorithm propagates the strongest value, the guard belongs on
the current **path** instead of global (error-log "var-Hoisting", second finding). Before "done",
log a **completion marker** (see error-log "StackOverflow … verschluckt").
Assign state variables (`visited`) **before** the first call site (hoisting!).

## Testing scripts with GUI dialogs headless (stub `window`, call the service layer directly)
**Purpose:** Verify script suites (e.g. import ↔ export of a file) headless whose `execute()`
functions call `window.confirm/alert/promptOpenFile/promptSaveFile` directly and ungated, without a
dialog blocking the process.
**Engine tested:** GraalJS, jArchi 1.11.0, headless (model not saved). **Status:** 2026-09-03
1. **Overwrite the `window` global before the service scripts are loaded:**
   ```js
   window = {
       alert: function(msg){ console.log("[alert] " + msg); },
       confirm: function(msg){ return true; },          // auto-OK, otherwise it hangs headless
       promptOpenFile: function(){ return null; },
       promptSaveFile: function(){ return null; }
   };
   ```
2. **Call the service functions directly and skip file parsing** if only the diff/apply logic is of
   interest: build already parsed records (`{propertyKey: value}`) by hand. For the export, on the
   other hand, let the **real** round trip run through to the file (a dry run often does not call
   the actual engine at all) and read the file back.
3. **Mind the load order:** load modules with `if (typeof X === 'undefined') load(...)` guards only
   when their dependencies are already there — otherwise (possibly wrong) relative paths are
   reached.
4. **`java.io.tmpdir` has a trailing backslash on Windows** — build output paths with
   `new (Java.type("java.io.File"))(tmpdir, "datei.xlsx").getAbsolutePath()` instead of string
   concatenation (otherwise a double separator → COM `SaveAs` fails).

## Round-trip identifier: write and read side from ONE source
**Purpose:** In every export ↔ import round trip over an identifier (e.g. a `"Name <id>"` token in
a file), exactly one function produces the format and exactly one function produces the set of all
identifiers of an element. If export, dropdown/selection list and import matching drift apart,
re-importing an **unchanged** file silently deletes or duplicates (error-log 2026-09-04
"Roundtrip-Stabilität").
**Engine tested:** GraalJS, jArchi 1.11.0, headless. **Status:** 2026-09-04
```js
// all identifiers under which an element is addressable (order = display priority)
function conceptIdentifiers(c) {
    var ids = [];
    ["Contact.EMail", "Custom-ID"].forEach(function (k) { var v = c.prop(k); if (v) ids.push(String(v)); });
    ids.push(c.id);
    return ids;
}
// the ONLY format function — used by cell value AND selection list
function formatRelationValue(c) {
    var ids = conceptIdentifiers(c);
    return (ids.length > 1) ? (c.name + " <" + ids[0] + ">") : c.name;
}
// "does this token mean this element?" = intersection, not equality with ONE identifier
function tokenMatches(tokenId, c) { return conceptIdentifiers(c).indexOf(tokenId) >= 0; }
```
**Notes:**
- The import parser treats the bracket group as optional (`/^([^<]+)(?:\s*<([^>]*)>)?$/`), so old and
  new formats work side by side.
- Deduplicate warnings in such format functions (`warnOnce(key + ":" + c.id, msg)`) — they are
  called many times per element.
- **Verification:** import → export → re-import of the same file; compare relationship IDs
  before/after (no-op) and count elements per name. Use fixtures with **all** identifier sources
  set at the same time.

## Identifying relationships via `specialization` instead of `name`
**Purpose:** One field holds several relationships whose visible `rel.name` varies with the target
(e.g. "User (Org)" vs. "User"). `r.name` is then no longer usable as a matching/dedup key. Solution:
a FIXED relationship specialization as identification anchor; the name stays cosmetic.
**Engine tested:** GraalJS, jArchi 1.11.0, headless (export + re-import no-op). **Status:** 2026-09-04
```js
// Create
var rel = model.createRelationship("serving-relationship", nameFor(target), target, el);
try { model.createSpecialization("User", "serving-relationship"); } catch (e) {}  // not idempotent
rel.specialization = "User";                 // ONLY the American spelling on relationships!

// Find again (mind the direction: the element is the target here -> inRels)
var existing = $(el).inRels("serving-relationship").filter(function (r) {
    return r.specialization === "User";      // return a boolean (GraalJS)
});
```
**Note:** Import and export side must use exactly the same matching rule. Existing relationships
without the specialization are invisible to the matcher afterwards → migrate if necessary.

## Specialization is a native attribute — read and write path must use the same source
**Problem:** In jArchi, ArchiMate specializations exist as a **native** concept attribute
(`el.specialization`). Grown scripts often keep a property with the same meaning next to it.
If one side reads the native attribute and the other writes only the property, every change
disappears silently: the import reports success, the next export shows the old value again.

**Rule:** Use the same source in the **read and write path** — and if a property exists as a
secondary matching key, keep both in sync:

```js
// read
oldVal = element.specialization || "";

// write
try { model.createSpecialization(newVal, elementType); } catch (e) {}  // not idempotent
el.specialization = newVal ? newVal : null;                            // clear with null, not ""
el.prop("Specialization", newVal);                                     // optional mirror, kept in sync
```

**Pitfalls behind it:** A flag computed on one side only (e.g. when compiling the export schema)
is always `undefined` on the other side — the intended branch is dead code.
`element[propKey]` for a property key such as `"Info.Specialization"` is always `undefined`: a
property key is not a JS attribute name.

**Status:** 2026-09-04

## Shared library via `load()`
**Purpose:** Several scripts in a folder share helpers instead of copying them. jArchi has no
`require`; the module tool is `load(path)` (both engines).
**Engine tested:** GraalJS, headless. **Status:** 2026-09-07
```js
// Library: ONE global, revealing-module IIFE
var MyLib = (function () { "use strict"; /* ... */ return { concept: concept, /* ... */ }; })();

// Inclusion in every script:
var SCRIPT_DIR = (typeof __DIR__ !== "undefined" && __DIR__) ? String(__DIR__) : "";
if (!SCRIPT_DIR) { console.error("Bitte aus der gespeicherten Datei starten."); exit(); }
if (typeof MyLib === "undefined") load(SCRIPT_DIR + "lib-my.ajs");
if (typeof MyLib === "undefined") { console.error("lib-my.ajs nicht geladen."); exit(); }
```
**Notes:**
- `__DIR__` **already** ends in a path separator → `SCRIPT_DIR + "datei.ajs"`, never `+ "/datei.ajs"`.
- `__DIR__` is undefined in the GUI for an **unsaved** editor buffer → the guard is mandatory.
- A wrong `load()` path stays **silent** if the guard variable is already defined → hence the
  **second** check after `load()`.
- No copies of the same scripts in a second folder (error-log 2026-09-07 "Nested View").

## Layout helpers: three rules a library should enforce
**Purpose:** Make the three mistakes that keep recurring in layout scripts structurally impossible.
**Engine tested:** GraalJS, headless (verified by save → reload). **Status:** 2026-09-07
```js
// 1) ONE placement call — encapsulates absolute (view) vs. parent-relative (nesting)
function addTo(parent, el, x, y, w, h) { return parent.add(el, x, y, w, h); }
addTo(view,     el, absX, absY, w, h);   // level 1
addTo(parentDO, el, relX, relY, w, h);   // from level 2 -> REAL nesting
// never parentDO.children().add(...)  (does not exist)

// 2) Traversal with a visited set that cannot be switched off (+ maxDepth, counter for cycle aborts)

// 3) bounds is a snapshot — setBounds writes it back; null = leave the value unchanged
function setBounds(o, x, y, w, h) {
    var b = o.bounds;
    if (x != null) b.x = x; if (y != null) b.y = y;
    if (w != null) b.width = w; if (h != null) b.height = h;
    o.bounds = b;
}
```
**Notes:**
- **Headless testing of selection-based scripts:** helpers such as `selectedElements(fallback)`
  use the selection if there is one, and otherwise a configured fallback (selector string,
  ID array, view name or function). This makes scripts testable headless without changing their
  GUI operation.
- **Completion marker `=== fertig ===`** in every script: headless it is the only proof that no
  StackOverflow happened — that also gives exit 0 with empty stderr.
- **Coordinate systems:** the `bounds` of a nested object are **parent-relative**. Objects with
  different parents must not be aligned together;
  `$(diagramObject).parent()` returns the parent object (or the view) and is suitable for the check.

## Resolving the selection scope (model / folder recursive / view / single selection)
**Purpose:** A script should process exactly what the user marked in the model tree or in a view
— and still run sensibly headless (empty selection).
**Engine tested:** GraalJS, jArchi 1.11.0, **verified headless** against
`tests/models/broken-test.archimate` (53/53 assertions).
**Status:** 2026-09-15
```js
function conceptOf(o) { return (o && o.concept) ? o.concept : o; }
var IGNORED = ["archimate-model","folder","archimate-diagram-model","canvas-model",
               "sketch-model","diagram-model-note","diagram-model-group","diagram-model-reference"];

// Folder RECURSIVE: children() returns concepts AND subfolders (type === "folder").
// Do NOT use $(folder).find("element") - it also returns diagram objects and
// pulls in concepts from views outside the folder.
function collectFolder(folder, add, visited) {
    if (!folder || !folder.id || visited[folder.id]) return;
    visited[folder.id] = true;                       // visited set: mandatory for every recursion
    $(folder).children().each(function (child) {
        if (child.type === "folder") collectFolder(child, add, visited);
        else add(child);
    });
}

$(selection).each(function (o) {
    if (o.type === "archimate-model" || (MODEL_ID && o.id === MODEL_ID)) { /* whole model */ }
    else if (o.type === "folder")                  collectFolder(o, add, {});
    else if (o.type === "archimate-diagram-model") { $(o).find("element").each(add);
                                                     $(o).find("relationship").each(add); }
    else                                           add(o);   // element/relationship, tree OR canvas
});
```
**Verified facts (headless, 1.11.0):**
- `$(selection).size() === 0` headless → fall back to the whole model **with a WARN line**
  (golden rule: never rely on `selection`).
- **Model node:** `model.type === "archimate-model"` AND `$(model).first().id === model.id` —
  **both** detection routes hold; `$(model)` can be used headless as a stand-in for the tree selection.
- **Folder:** `$(folder).children()` works on the folder proxy and returns subfolders as
  entries with `type === "folder"` → recursion. `folder.createFolder(name)` and `folder.add(concept)`
  (= move) exist; `model.createFolder` does **not** exist. `$("folder")` also returns nested
  subfolders.
- **Dedupe via `conceptOf(o).id`** is mandatory: the same concept is reachable twice via folder +
  canvas object + view.
- **Detect a relationship** without a type list: `c.source !== undefined && c.target !== undefined`.
- A folder proxy has **no** `.concept` (`undefined`) → `conceptOf()` returns it unchanged,
  hence the additional `IGNORED` type list.

## Making a selection-dependent script testable headless (`SCOPE_OVERRIDE` + `load()`)
**Purpose:** The GUI selection cannot be simulated headless — but the scope resolution can, if
the source of the selection is a single, overridable place.
**Engine tested:** GraalJS, verified headless (2026-09-15).
```js
// In the production script (one line, no further test logic):
var scopeSource = (typeof SCOPE_OVERRIDE !== "undefined" && SCOPE_OVERRIDE) ? SCOPE_OVERRIDE : $(selection);

// In the probe script:
var SCOPE_OVERRIDE = null;                       // declared => probe mode, null => fallback path
function run(ov) { SCOPE_OVERRIDE = ov; load(__DIR__ + "pfad/zum/skript.ajs"); return RESULT; }
run($("folder").filter(function(f){ return f.name === "Application"; }));
```
**Notes:**
- `load()` shares the global scope: top-level `var`s of the probe are visible in the loaded script,
  and the loaded script can return its result via a global `var RESULT = ...`.
  Calling `load()` on the same script several times in one run works (it is evaluated anew each time).
- Tie `console.clear()` in the production script to `typeof SCOPE_OVERRIDE === "undefined"`, otherwise
  every run clears the probe output (GUI).
- The override may be a collection **or** an array, as long as `each`/`forEach` and `size`/`length`
  are queried.

## Bootstrap: `load()` inside an IIFE still defines globals
**Purpose:** Attach a script to a shared logger/config chain without crashing in the GUI on an
unsaved editor buffer and without dying silently when the library is missing.
**Engine tested:** GraalJS (jArchi 1.11.0), verified headless 2026-09-15
**Status:** 2026-09-15

```js
(function () {
    var dir = (typeof __DIR__ !== "undefined" && __DIR__) ? String(__DIR__) : "";
    // config BEFORE logger: otherwise the logger declares its own
    // GLOBAL_CONFIG fallback and thereby shadows logLevel/isDryRun.
    if (typeof GLOBAL_CONFIG === 'undefined') { try { load(dir + "lib/config-global.ajs"); } catch (e) {} }
    if (typeof Logger === 'undefined') { try { load(dir + "lib/util-logger.ajs"); } catch (e) {} }
})();
if (typeof Logger === 'undefined') {
    var Logger = { log: function (level, message) { console.log("[" + level + "] " + message); } };
    Logger.log("WARN", "util-logger.ajs nicht geladen - Inline-Fallback aktiv.");
}
```
**Notes:**
- **VERIFIED:** `load()` called from a function scope still defines the variables of the loaded
  script **globally** — the `var Logger` from the library is visible after the IIFE. Proven by
  the fallback WARN line **not** appearing in the headless run.
- **The order is not cosmetic.** Loading the logger first makes `isDryRun` permanently `false`,
  because its fallback sets `GLOBAL_CONFIG` and the `typeof` guard no longer applies afterwards.
  The error is silent — the dry run simply writes.
- Never touch `__DIR__` raw (error-log 2026-06-19), but the `try/catch` is needed too: without
  it a failed `load()` aborts the whole script instead of running into the fallback.
- `tools/lint-std-conformance.ps1` checks these conventions mechanically.

## Show a dialog only in the GUI, skip it headless
**Purpose:** A destructive script keeps its safety prompt in the GUI and is still testable
headless (golden rule: every dialog hangs the CLI until the timeout).
**Engine tested:** GraalJS (jArchi 1.11.0), verified headless 2026-09-15
**Status:** 2026-09-15

```js
function isWorkbenchRunning() {
    try { return Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning(); }
    catch (e) { return false; }
}

var isDryRun = (typeof GLOBAL_CONFIG !== 'undefined') ? !!GLOBAL_CONFIG.isDryRun : true;
if (!isDryRun && isWorkbenchRunning()) {
    if (!window.confirm("Produktivlauf?")) { isDryRun = true; }
}
```
**Notes:**
- `PlatformUI.isWorkbenchRunning()` is `false` headless (api-cheatsheet) — unlike
  `Display.getCurrent()`, which returns an object and is **not** usable as a headless test.
- With this, several delete/cleanup scripts became runnable headless for the first time (before,
  the `confirm` blocked).
- `GLOBAL_CONFIG.isDryRun` stays the truth; the dialog can only brake **additionally**,
  never turn a dry run into a production run.

## A dry run that does not lie: overlay instead of "just don't write"
**Purpose:** For scripts that read back their **own** written value (propagation along
relationships), merely "skipping the write" distorts the result.
**Engine tested:** GraalJS (jArchi 1.11.0)
**Status:** 2026-09-15

```js
var simulated = {};                                   // id -> value a real run would write
function readVal(e) {
    if (isDryRun && Object.prototype.hasOwnProperty.call(simulated, e.id)) return simulated[e.id];
    return e.prop(KEY);
}
function writeVal(e, v) {
    if (isDryRun) { simulated[e.id] = v; return; }
    e.prop(KEY, v, false);
}
```
**Notes:**
- Without the overlay, the comparison in the dry run always sees the **old** value, the condition
  "is the target value stronger?" is permanently true, and the counter reports a multiple of the
  real changes (occurred in a propagation along `serving` chains).
- Rule of thumb: a dry run without an overlay is enough only as long as the script does **not**
  read its own written value back.

## EMF object behind a proxy (reflection) — e.g. creating a DiagramModelImage
**Purpose:** Create objects/features that the jArchi proxy API does not offer (here: a
`DiagramModelImage` on a view, which `createObject` does not know) with Archi's **own** factory, so
that the saved file matches the GUI behaviour exactly.
**Engine tested:** GraalJS (jArchi 1.12.0, Archi 5.10.0), headless. Verified by save → reload.
**Status:** 2026-10-14 (`tests/build-fixture-specializations.ajs`)

```js
var EObjectProxy = Java.type("com.archimatetool.script.dom.model.EObjectProxy");
var getEObject = EObjectProxy.class.getDeclaredMethod("getEObject");   // protected
getEObject.setAccessible(true);
var viewEO = getEObject.invoke(view);                                     // IArchimateDiagramModel

var Factory = Java.type("com.archimatetool.editor.diagram.ArchimateDiagramModelFactory");
var Pkg = Java.type("com.archimatetool.model.IArchimatePackage");
var dmi = new Factory(Pkg.eINSTANCE.getDiagramModelImage()).getNewObject(); // palette defaults, 200x150
dmi.setBounds(700, 40, dmi.getBounds().getWidth(), dmi.getBounds().getHeight());
dmi.setImagePath(m.createImage(pngPath).path);                           // image in the ArchiveManager
viewEO.getChildren().add(dmi);
m.save(target);
```
**Notes:**
- A direct call `proxy.getEObject()` fails (`Unknown identifier`, protected); via
  `Class.getDeclaredMethod` + `setAccessible(true)` it works (OSGi bundles are not JPMS modules).
- Changes to the EObject go **past the CommandStack** (no undo, no jArchi checks such as validity
  of relationships). Use only for fixtures/oracles, not in user scripts.
- Back to the proxy: `$(eObject)` needs a *current model*; in scripts that load their own model,
  reload the model (`$.model.load(target)`) and search via `m.find(...)`/`$(view).find()`.

## Archi's computed geometry from an off-screen viewer (polylines, anchors, figure bounds)
**Purpose:** read what Archi actually draws (connection point lists, anchor reference points, figure bounds incl.
decorations and labels) instead of re-deriving it, and create bendpoints exactly as the GUI would
(`ManualBendpointEditPolicy`: offset = point - anchor reference point).
**Engine tested:** GraalJS (jArchi 1.12.0, Archi 5.10.0, draw2d 3.23.100), headless, Windows at 150 %.
**Status:** 2026-10-14 (`tests/build-fixture-conn-to-conn.ajs`)

```js
// FIRST statement of the script: otherwise draw2d scales everything by the display zoom (error-log 2026-10-14).
Java.type("java.lang.System").setProperty("draw2d.enableAutoscale", "false");

var DiagramUtils = Java.type("com.archimatetool.editor.diagram.util.DiagramUtils");
var Shell = Java.type("org.eclipse.swt.widgets.Shell");
var shell = new Shell();                                  // fine headless (renderViewToFile does the same)
try {
  var viewer = DiagramUtils.createViewer(getEO(view), shell);   // getEO: "EMF object behind a proxy (reflection)"
  var root = viewer.getRootEditPart().getFigure();
  if (String(root.getClass().getSimpleName()) !== "FreeformViewport") { console.error("autoscale on"); exit(); }
  root.validate();                                        // routes the connections
  var fig = viewer.getEditPartRegistry().get(getEO(connProxy)).getFigure();
  var pts = fig.getPoints();                              // PointList: pts.size(), pts.getPoint(i), pts.getMidpoint()
  var ref = fig.getSourceAnchor().getReferencePoint().getCopy();
  fig.translateToRelative(ref);                           // model coordinates
  fig.getBounds();                                        // includes decorations, label, +10 for line jumps
} finally {
  shell.dispose();
}
```
**Notes:**
- `viewer.getControl()` is a plain `Canvas` (no `getLightweightSystem()`); `validate()` on the root figure is enough.
- The viewer is live: model changes made through jArchi afterwards update its figures. Open a fresh viewer after
  reloading a saved model to report what the file renders as.
- Read-only use of Archi internals; nothing here goes through the command stack.
- Private helpers of an Archi class are reachable by reflection, e.g. the corner size the anchor uses
  (tested 2026-10-14, `tests/build-fixture-anchors.ajs`):
  ```js
  var OA = Java.type("com.archimatetool.editor.diagram.editparts.OrthogonalAnchor");
  var getCorner = OA.class.getDeclaredMethod("getCornerDimension", Java.type("org.eclipse.draw2d.IFigure").class);
  getCorner.setAccessible(true);
  var anchor = connFig.getSourceAnchor();
  if (anchor instanceof OA) { var d = getCorner.invoke(anchor, ownerFigure); /* d.width, d.height */ }
  ```
- Self-check for a port: compute the expected value in plain JS inside the oracle script (Java int semantics:
  `trunc(v) = v < 0 ? Math.ceil(v) : Math.floor(v)`, no `Math.trunc` for Nashorn; Java floats via `Math.fround`, which is ES6 = GraalJS only) and print
  a `CHECK n/m` summary next to Archi's numbers. A mismatch shows a misread rule before Beam is written.

## Class from another Archi bundle (OSGi `loadClass` + reflection), e.g. the model Validator
**Purpose:** call Archi code that jArchi's class loader cannot see (`Java.type` → "Access to host class … is not
allowed or does not exist."), here `com.archimatetool.hammer.validation.Validator` ("Validate Model").
**Engine tested:** GraalJS (jArchi 1.12.0, Archi 5.10.0), headless. **Status:** 2026-10-14 (`tests/probe-validator.ajs`)
```js
var Platform = Java.type("org.eclipse.core.runtime.Platform");
var bundle = Platform.getBundle("com.archimatetool.hammer");
var V = bundle.loadClass("com.archimatetool.hammer.validation.Validator");   // also activates the lazy bundle
var IArchimateModel = Java.type("com.archimatetool.model.IArchimateModel");   // visible: jArchi imports the model
var validator = V.getConstructor(IArchimateModel.class).newInstance(getEO(model)); // getEO: "EMF object behind a proxy (reflection)"
var result = validator.validate();                         // java.util.List: result.size(), result.get(i)
var store = bundle.loadClass("com.archimatetool.hammer.ArchiHammerPlugin")
                  .getMethod("getInstance").invoke(null).getPreferenceStore();
var IIssueCategory = bundle.loadClass("com.archimatetool.hammer.validation.issues.IIssueCategory");
if (IIssueCategory.isInstance(result.get(0))) { /* ... */ }  // instanceof needs the Class object
```
**Notes:**
- Objects returned by such classes are ordinary host objects: their public methods (`getIssues()`, `getName()`)
  can be called directly; only the *type* is unreachable by name.
- Lazy bundles are in state 8 (STARTING) until the first class load; `loadClass` moves them to 32 (ACTIVE), so plugin
  singletons (`getInstance()`) are set. `bundle.start(Bundle.START_TRANSIENT)` is a harmless fallback.
- Read-only use. Check plugin preferences (`store.getBoolean(k)` vs `getDefaultBoolean(k)`) when the result depends
  on them; a headless run uses the same workspace (and preferences) as the GUI unless `-data` is given.

## Archi's GUI connection rule without a GUI (`ArchimateDiagramConnectionPolicy` statics by reflection)
**Purpose:** ask the editor's own "may this line be drawn from A to B with type T?" (palette tools, incl. plain
connections and connection ends) headlessly, e.g. to oracle-test Beam's canvas rules.
**Engine tested:** GraalJS (jArchi 1.12.0, Archi 5.10.0), headless. **Status:** 2026-10-15 (`tests/build-fixture-conn-from-conn.ajs`)
```js
var P = Java.type("com.archimatetool.editor.diagram.policies.ArchimateDiagramConnectionPolicy").class;  // visible to jArchi
var IConnectable = Java.type("com.archimatetool.model.IConnectable").class;
var EClassC = Java.type("org.eclipse.emf.ecore.EClass").class;
var isSrc = P.getDeclaredMethod("isValidConnectionSource", IConnectable, EClassC);          // package-private static
var isConn = P.getDeclaredMethod("isValidConnection", IConnectable, IConnectable, EClassC);
isSrc.setAccessible(true); isConn.setAccessible(true);
var pkg = Java.type("com.archimatetool.model.IArchimatePackage").eINSTANCE;
var type = pkg.getEClassifier("AssociationRelationship");   // or pkg.getDiagramModelConnection() for a plain line
var ok = isSrc.invoke(null, getEO(srcProxy), type) && isConn.invoke(null, getEO(srcProxy), getEO(tgtProxy), type);
```
**Notes:**
- `getEO`: section "EMF object behind a proxy (reflection)" above. Read-only; works on a live, unsaved model.
- The statics only judge the end *types*. In the editor an end must also be a `NodeEditPart`: figures and ArchiMate
  connections are, plain connections are not (error-log 2026-10-15 "Conn-from-conn oracle").
