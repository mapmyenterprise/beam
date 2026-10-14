# jArchi vs. „normales" JavaScript

> Zentrale Referenz für den jArchi-Spezialisten. Hier stehen die **Unterschiede zu
> Browser-/Node-JavaScript**, die immer wieder zu Fehlern führen. Wird laufend ergänzt.
> Fehler-Learnings → [error-log.md](error-log.md). Engine-Details → [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).

## 1. Es ist KEIN Node.js und KEIN Browser
- **Kein `require()`, kein `import` von npm-Modulen, kein `package.json`, kein `node_modules`.**
- **Kein DOM**, kein `document`, kein echtes `window` (es gibt ein jArchi-`window` mit Dialogen — siehe unten).
- **Kein `fetch`/`XMLHttpRequest`** standardmäßig. HTTP geht nur über Java-Interop (`Java.type('java.net.http.HttpClient')`) oder jArchi-Premium-Helfer.
- **Kein `setTimeout`/`setInterval`/Event-Loop.** Skripte laufen synchron von oben nach unten.
- Laufzeit ist eine **JVM-JavaScript-Engine** (Nashorn ODER GraalVM JS), nicht V8.

## 2. Die jArchi-Globals (gibt es in normalem JS nicht)
| Global | Bedeutung |
|---|---|
| `$` bzw. `jArchi` | jQuery-artiger Selektor; gibt eine Collection zurück. `$("element")`, `$(".Name")`, `$("#id")` |
| `model` | aktuelles Modell. **GUI:** das gewählte Modell — **wirft beim Zugriff, wenn im Model-Tree nichts markiert ist** (nicht `null`!); Guard via `try { hasModel = !!model } catch(e){}`. **Headless:** nur gesetzt, wenn `--loadModel` übergeben wurde |
| `selection` | aktuell selektierte Objekte. **Headless immer leer** → siehe [headless-cli.md](headless-cli.md) |
| `console` | `console.log/print/println/error/clear`, `setText`, `setTextColor/setDefaultTextColor`, `show()/hide()` (GUI). **Kein `console.warn`** (`dom/ui/Console.java`, 1.12.0). Headless: `log` → stdout |
| `window` | jArchi-Dialoge: `window.alert/prompt/confirm`, `window.promptOpenFile()` u. a. — **GUI-only, blockieren headless** |
| `shell` | SWT-Shell (GUI) |
| `$.fs` | Datei-Helfer: nur `$.fs.writeFile(path, str[, encoding])` (`dom/jarchi/FS.java`). **Kein `deleteFile`** in 1.12.0 |
| `exit()` | Skript **sauber** beenden — IMMER statt `throw` (throw crasht die Engine!) |

## 3. Spezielle Datei-Variablen / Funktionen
- `__FILE__`, `__DIR__`, `__LINE__` — aktueller Skriptpfad/-zeile.
- `__SCRIPTS_DIR__` — das jArchi-Scripts-Verzeichnis.
- `load("relative/or/abs/path.js")` — anderes Skript einbinden (statt `require`).
- Script-Dateiendung ist **`.ajs`** (auch `.js` möglich).

## 4. Java-Interop statt Standardbibliothek
Vieles, was man in Node aus npm zieht, kommt hier aus der JVM:
```js
var File   = Java.type("java.io.File");
var Files  = Java.type("java.nio.file.Files");
var Paths  = Java.type("java.nio.file.Paths");
var List   = Java.type("java.util.ArrayList");
```
- JS-Array ↔ Java-Array/Collection: ggf. `Java.to(arr, "java.lang.String[]")` / `Java.from(javaList)`.
- **Engine-Unterschiede bei Java-Interop und ES-Version sind real** → [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).
- `Java.type` only sees the JDK and the bundles jArchi imports (Archi editor/model, SWT, draw2d/GEF). Classes of other
  Archi plugins (e.g. `com.archimatetool.hammer`, the Validator) fail with "Access to host class … is not allowed or
  does not exist." → load them through OSGi: `Platform.getBundle(id).loadClass(name)` + reflection
  ([patterns.md](patterns.md) "Class from another Archi bundle", error-log 2026-10-14 "Validator oracle").

## 5. Selektor-/Collection-Modell (jArchi-spezifisch)
- `$(...)` liefert nie `null`, sondern eine (evtl. leere) Collection. Größe: `.size()`.
- Iteration mit **`.each(fn)`** (nicht `forEach` auf der Collection).
- Wichtige Methoden: `.filter()`, `.add()`, `.children()`, `.parent()`, `.find()`, `.first()`, `.attr()`, `.prop()`, `.clone()`, `.delete()`.
- Properties am Objekt: `o.prop("key")` lesen, `o.prop("key","val")` setzen, `o.removeProp("key")`, `o.prop()` → Liste der Keys.
- Kern-Attribute: `o.name`, `o.type`, `o.id`, `o.documentation`.

## 6. Modell-Operationen
```js
var e = model.createElement("business-actor", "Kunde");
var r = model.createRelationship("assignment-relationship", "", src, tgt);
var v = model.createArchimateView("Überblick");
v.add(e, 10, 10, 120, 55);
model.save();              // GUI: aktuelles Modell
// Headless: mit --loadModel geöffnetes Modell; Speichern explizit prüfen
```

## 6a. Module: `load()` **und** `require()` stehen zur Verfügung
Verifiziert 2026-09-21, jArchi 1.12.0 / GraalVM, headless:

```
typeof load    = function      typeof __DIR__  = string  (mit abschließendem Trennzeichen)
typeof require = function      typeof __FILE__ = string
load(__DIR__ + "lib/mod.js")   -> Variablen landen im globalen Scope
require("./lib/mod")           -> liefert module.exports   {"greeting":"from-require"}
```

**Präzisierung zur Golden Rule 1:** `require` ist **nicht** pauschal verboten. Für **lokale
Moduldateien** funktioniert es (CommonJS-artig, `module.exports` wird ausgewertet). Was es nicht gibt,
ist eine Auflösung für **npm-Pakete** — es existiert kein `node_modules`, kein Paketmanager, keine
Node-Standardlibrary. Verboten bleiben also npm-Pakete, DOM, `fetch`, `setTimeout`.

`__DIR__` endet bereits auf einen Pfadtrenner: `load(__DIR__ + "lib/x.js")`, nicht `+ "/lib/x.js"`.

## 7. Typische Stolperfallen (Kurzliste)
- `window.prompt()`/Dateidialoge **headless = Hänger** → Timeout. Skripte „headless-safe" schreiben.
- `selection` ist headless leer → über `$(...)`/`model` arbeiten.
- Kein `console.log` sichtbar ohne `-consoleLog` in der CLI.
- GraalVM ist strenger als Nashorn (ASI, Typen, Java-Interop) — Skript kann in GUI laufen, headless (anderer Engine-Default) brechen.
- **`var`-Hoisting:** Funktionsdeklarationen werden vollständig gehoistet, `var x = {}` nur als
  Deklaration. Ruft man eine Funktion oberhalb ihrer Definition auf, müssen ihre Zustandsvariablen
  (Visited-Set, Cache, Zähler) **vor der Aufrufstelle** zugewiesen sein (error-log 2026-09-14).
- **Excel-Seriennummern (OADate):** Tag 0 = 1899-12-30; Rückrechnung
  `(Date.UTC(y, m-1, d) - Date.UTC(1899, 11, 30)) / 86400000`, Jahr nie hartcodieren (error-log 2026-09-08).

---
*Ergänze diese Datei, sobald ein neuer struktureller Unterschied bestätigt ist.*
