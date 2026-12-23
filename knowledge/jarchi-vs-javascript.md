# jArchi vs. "normal" JavaScript

> Central reference for the jArchi specialist. It lists the **differences from
> browser/Node JavaScript** that keep causing errors. It is extended continuously.
> Lessons from errors: [error-log.md](error-log.md). Engine details: [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).

## 1. It is NOT Node.js and NOT a browser
- **No `require()` of npm modules, no `import` of npm modules, no `package.json`, no `node_modules`.** (Local module files work with `require`; see section 6a.)
- **No DOM**, no `document`, no real `window` (there is a jArchi `window` with dialogs; see below).
- **No `fetch`/`XMLHttpRequest`** by default. HTTP only works through Java interop (`Java.type('java.net.http.HttpClient')`) or jArchi premium helpers.
- **No `setTimeout`/`setInterval`/event loop.** Scripts run synchronously from top to bottom.
- The runtime is a **JVM JavaScript engine** (Nashorn OR GraalVM JS), not V8.

## 2. The jArchi globals (not present in normal JS)
| Global | Meaning |
|---|---|
| `$` bzw. `jArchi` | jQuery-like selector; returns a collection. `$("element")`, `$(".Name")`, `$("#id")` |
| `model` | current model. **GUI:** the selected model; **throws on access if nothing is selected in the model tree** (not `null`!); guard with `try { hasModel = !!model } catch(e){}`. **Headless:** only set if `--loadModel` was passed |
| `selection` | currently selected objects. **Always empty headless**; see [headless-cli.md](headless-cli.md) |
| `console` | `console.log/print/println/error/clear`, `setText`, `setTextColor/setDefaultTextColor`, `show()/hide()` (GUI). **No `console.warn`** (`dom/ui/Console.java`, 1.12.0). Headless: `log` goes to stdout |
| `window` | jArchi dialogs: `window.alert/prompt/confirm`, `window.promptOpenFile()` and others; **GUI-only, they block headless** |
| `shell` | SWT-Shell (GUI) |
| `$.fs` | file helper: only `$.fs.writeFile(path, str[, encoding])` (`dom/jarchi/FS.java`). **No `deleteFile`** in 1.12.0 |
| `exit()` | end the script **cleanly**; ALWAYS use it instead of `throw` (throw crashes the engine!) |

## 3. Special file variables / functions
- `__FILE__`, `__DIR__`, `__LINE__`: current script path/line.
- `__SCRIPTS_DIR__`: the jArchi scripts directory.
- `load("relative/or/abs/path.js")`: include another script (instead of `require`).
- The script file extension is **`.ajs`** (`.js` is also possible).

## 4. Java interop instead of a standard library
Much of what you pull from npm in Node comes from the JVM here:
```js
var File   = Java.type("java.io.File");
var Files  = Java.type("java.nio.file.Files");
var Paths  = Java.type("java.nio.file.Paths");
var List   = Java.type("java.util.ArrayList");
```
- JS array <-> Java array/collection: use `Java.to(arr, "java.lang.String[]")` / `Java.from(javaList)` where needed.
- **Engine differences in Java interop and ES version are real**; see [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).
- `Java.type` only sees the JDK and the bundles jArchi imports (Archi editor/model, SWT, draw2d/GEF). Classes of other
  Archi plugins (e.g. `com.archimatetool.hammer`, the Validator) fail with "Access to host class … is not allowed or
  does not exist." → load them through OSGi: `Platform.getBundle(id).loadClass(name)` + reflection
  ([patterns.md](patterns.md) "Class from another Archi bundle", error-log 2026-10-14 "Validator oracle").

## 5. Selector/collection model (jArchi-specific)
- `$(...)` never returns `null`, but a (possibly empty) collection. Size: `.size()`.
- Iterate with **`.each(fn)`** (not `forEach` on the collection).
- Important methods: `.filter()`, `.add()`, `.children()`, `.parent()`, `.find()`, `.first()`, `.attr()`, `.prop()`, `.clone()`, `.delete()`.
- Properties on the object: `o.prop("key")` reads, `o.prop("key","val")` sets, `o.removeProp("key")`, `o.prop()` returns the list of keys.
- Core attributes: `o.name`, `o.type`, `o.id`, `o.documentation`.

## 6. Model operations
```js
var e = model.createElement("business-actor", "Kunde");
var r = model.createRelationship("assignment-relationship", "", src, tgt);
var v = model.createArchimateView("Überblick");
v.add(e, 10, 10, 120, 55);
model.save();              // GUI: current model
// Headless: the model opened with --loadModel; check saving explicitly
```

## 6a. Modules: `load()` **and** `require()` are available
Verified 2026-09-21, jArchi 1.12.0 / GraalVM, headless:

```
typeof load    = function      typeof __DIR__  = string  (with trailing separator)
typeof require = function      typeof __FILE__ = string
load(__DIR__ + "lib/mod.js")   -> variables end up in the global scope
require("./lib/mod")           -> returns module.exports   {"greeting":"from-require"}
```

**Clarification of golden rule 1:** `require` is **not** forbidden across the board. For **local
module files** it works (CommonJS-like, `module.exports` is evaluated). What does not exist
is resolution of **npm packages**: there is no `node_modules`, no package manager, no
Node standard library. So npm packages, DOM, `fetch` and `setTimeout` remain forbidden.

`__DIR__` already ends with a path separator: `load(__DIR__ + "lib/x.js")`, not `+ "/lib/x.js"`.

## 7. Typical pitfalls (short list)
- `window.prompt()`/file dialogs **headless = hang**, then timeout. Write scripts "headless-safe".
- `selection` is empty headless; work through `$(...)`/`model`.
- No `console.log` is visible without `-consoleLog` in the CLI.
- GraalVM is stricter than Nashorn (ASI, types, Java interop). A script can run in the GUI and break headless (different engine default).
- **`var` hoisting:** function declarations are hoisted completely, `var x = {}` only as a
  declaration. If a function is called above its definition, its state variables
  (visited set, cache, counter) must be assigned **before the call site** (error-log 2026-09-14).
- **Excel serial numbers (OADate):** day 0 = 1899-12-30; conversion back:
  `(Date.UTC(y, m-1, d) - Date.UTC(1899, 11, 30)) / 86400000`; never hard-code the year (error-log 2026-09-08).

---
*Extend this file as soon as a new structural difference is confirmed.*
