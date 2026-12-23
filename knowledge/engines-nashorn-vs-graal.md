# jArchi engines: Nashorn vs. GraalVM JS

**Both** engines are installed on this machine (jArchi 1.11.0):
- `com.archimatetool.script.nashorn` → **Nashorn** (legacy, ES5 + parts of ES6)
- `com.archimatetool.script/lib/js-scriptengine-24.1.2.jar` → **GraalVM JS** (modern, ES2022+)

The active engine is chosen in Archi under *Preferences → Scripting* and stored in
`%APPDATA%/Archi/.metadata/.plugins/org.eclipse.core.runtime/.settings/com.archimatetool.script.prefs`
**Headless, a different default can apply than in the GUI**; always keep that in mind.

## Why this matters
A script that runs in the GUI (e.g. Nashorn) can break headless (e.g. GraalJS), and the other way round. For every engine-specific error, note the engine in [error-log.md](error-log.md).

## Known differences
| Topic | Nashorn | GraalVM JS |
|---|---|---|
| ES version | ES5 + some ES6 | ES2022+ (let/const/classes/template strings/arrow functions, full) |
| `Java.type(...)` | ✅ | ✅ |
| `load(url)` | ✅ | ✅ |
| `print()` | ✅ | only if enabled |
| `for each (x in obj)` | ✅ (Nashorn extension) | ❌ syntax error |
| `JavaImporter` / `with` | ✅ | `with` is forbidden in strict mode |
| Iterating a Java list | often directly with `for…of` | `Java.from()` may be needed |
| String/array extras | Nashorn's own | strictly per spec |
| ASI / loose syntax | more tolerant | stricter |
| `var arr = []; arr["k"]=…` tricks | more tolerant | stricter |

> ⚠️ The table is starting knowledge and partly version-dependent. Harden **confirmed** deviations from real tests here and link them in the error-log.

## Practical rules
1. **Choose the engine deliberately.** Prefer GraalJS for new scripts (future-proof), but test against the engine that runs in production.
2. **Write portably:** no `for each`, no `with`, no Nashorn-only builtins if the script is to run on both.
3. **Headless test = truth:** before calling a script "done", always run it through [../tools/run-jarchi.ps1](../tools/run-jarchi.ps1) against the target engine.
4. Determine the engine of a run: at the start of the script, e.g. `console.log(typeof Java, Java && Java.type ? "interop ok":"")`, or log the engine property.

## ✅ CONFIRMED GraalJS quirks (from production code, 2026-06-16)
1. **`throw` crashes the engine.** An uncaught `throw` (especially of a string) used to
   end a script causes a **PolyglotException / engine crash**. Always use **`exit()`**.
   See [error-log.md](error-log.md) "throw … PolyglotException".
2. **`prop(key, value)` needs a string.** `el.prop("Level", 3)` with a number fails;
   use `el.prop("Level", String(3))`. See error-log "prop(name, zahl)".
3. **Java string != JS string.** `new java.lang.String(...)` has only Java methods; cast with
   `String(x)` before JS use. See error-log "Java-String".
4. **`.filter(fn)` must return a real boolean.** `return obj;` (truthy object) gives a ClassCastException,
   because jArchi forces the return value to a Java `boolean`. Always `return !!cond;`. Nashorn forgives
   this, GraalJS does not. See error-log ".filter(fn)-Callback".

These four are the most common pitfalls in this user's practice.
