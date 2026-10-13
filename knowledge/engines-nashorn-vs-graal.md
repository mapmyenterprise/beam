# jArchi-Engines: Nashorn vs. GraalVM JS

Auf diesem Rechner sind **beide** Engines installiert (jArchi 1.11.0):
- `com.archimatetool.script.nashorn` → **Nashorn** (legacy, ES5 + Teile ES6)
- `com.archimatetool.script/lib/js-scriptengine-24.1.2.jar` → **GraalVM JS** (modern, ES2022+)

Die aktive Engine wird in Archi unter *Preferences → Scripting* gewählt und in
`%APPDATA%/Archi/.metadata/.plugins/org.eclipse.core.runtime/.settings/com.archimatetool.script.prefs`
abgelegt. **Headless kann ein anderer Default greifen als in der GUI** — immer mitdenken.

## Warum das wichtig ist
Ein Skript, das in der GUI (z. B. Nashorn) läuft, kann headless (z. B. GraalJS) brechen — und umgekehrt. Bei jedem Engine-spezifischen Fehler: Engine im [error-log.md](error-log.md) vermerken.

## Bekannte Unterschiede
| Thema | Nashorn | GraalVM JS |
|---|---|---|
| ES-Version | ES5 + einige ES6 | ES2022+ (let/const/Klassen/Template-Strings/Arrow voll) |
| `Java.type(...)` | ✅ | ✅ |
| `load(url)` | ✅ | ✅ |
| `print()` | ✅ | nur wenn aktiviert |
| `for each (x in obj)` | ✅ (Nashorn-Erweiterung) | ❌ Syntaxfehler |
| `JavaImporter` / `with` | ✅ | `with` im strict mode verboten |
| Java-Liste iterieren | oft direkt mit `for…of` | ggf. `Java.from()` nötig |
| String/Array-Extras | Nashorn-eigene | streng nach Spec |
| ASI / lockere Syntax | toleranter | strenger |
| `var arr = []; arr["k"]=…` Tricks | toleranter | strenger |

> ⚠️ Tabelle = Startwissen, teils versionsabhängig. **Bestätigte** Abweichungen aus echten Tests hier härten und im error-log verlinken.

## Praxisregeln
1. **Engine bewusst wählen.** Für neue Skripte GraalJS bevorzugen (zukunftssicher), aber gegen die Engine testen, die produktiv läuft.
2. **Portabel schreiben:** keine `for each`, kein `with`, keine Nashorn-only-Builtins, wenn das Skript auf beiden laufen soll.
3. **Headless-Test = Wahrheit:** vor „fertig" immer über [../tools/run-jarchi.ps1](../tools/run-jarchi.ps1) gegen die Zielengine laufen lassen.
4. Engine eines Laufs feststellen: am Skriptanfang z. B. `console.log(typeof Java, Java && Java.type ? "interop ok":"")` bzw. Engine-Property loggen.

## ✅ BESTÄTIGTE GraalJS-Quirks (aus Produktionscode, 2026-06-16)
1. **`throw` crasht die Engine.** Ein nicht gefangenes `throw` (v. a. eines Strings) zum
   Beenden löst eine **PolyglotException / Engine-Absturz** aus. → Immer **`exit()`**.
   Siehe [error-log.md](error-log.md) „throw … PolyglotException".
2. **`prop(key, value)` braucht einen String.** `el.prop("Level", 3)` mit Number schlägt fehl;
   `el.prop("Level", String(3))` nutzen. Siehe error-log „prop(name, zahl)".
3. **Java-String ≠ JS-String.** `new java.lang.String(...)` hat nur Java-Methoden; vor JS-Nutzung
   `String(x)` casten. Siehe error-log „Java-String".
4. **`.filter(fn)` muss echten Boolean liefern.** `return obj;` (truthy Objekt) → ClassCastException,
   weil jArchi den Rückgabewert zu Java-`boolean` zwingt. Immer `return !!cond;`. Nashorn verzeiht
   das, GraalJS nicht. Siehe error-log „.filter(fn)-Callback".

Diese drei sind die häufigsten Stolperfallen in der Praxis dieses Users.
