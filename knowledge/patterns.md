# Bewährte jArchi-Muster

Wiederverwendbare, getestete Bausteine. Jedes Muster, das sich im Headless-Test bewährt,
kommt hierher (mit kurzer Notiz, gegen welche Engine getestet).

## Vorlage für neuen Eintrag
```
## <Titel>
**Zweck:** …
**Engine getestet:** Nashorn / GraalJS / beide
**Stand:** YYYY-MM-DD

​```js
// Code
​```
**Hinweise:** …
```

---

## Headless-safe Logging-Header
**Zweck:** Reproduzierbarer Lauf-Header + frühe Modellprüfung.
**Engine getestet:** —
**Stand:** 2026-06-16
```js
console.clear();
console.log("=== " + (__FILE__ || "script") + " ===");
if (!model) { console.error("FEHLER: kein Modell (--loadModel fehlt)"); }
else { console.log("Modell '" + model.name + "': " +
       $("element").size() + " Elemente, " + $("relationship").size() + " Relationen"); }
```

## `concept()` – Diagramm-Objekt → Modell-Concept (DER Standard-Helper)
**Zweck:** Egal ob ein Objekt aus `selection` ein Canvas-Objekt oder ein Modell-Concept ist –
immer das Modell-Concept bekommen. Kommt in praktisch jedem selektionsbasierten Skript vor.
**Engine getestet:** beide (Produktionscode)
**Stand:** 2026-06-16
```js
function concept(o) { return (o && o.concept) ? o.concept : o; }
// Nutzung:
$(selection).each(function(o) { doStuff(concept(o)); });
```

## Sammeln-dann-Löschen (nie während Iteration löschen)
**Stand:** 2026-06-16
```js
var toDelete = $("#null");                 // leere Collection
coll.each(function(o) { toDelete.add(concept(o)); });
toDelete.each(function(e) { e.delete(); }); // zweite Schleife
```

## Bounds verändern (Snapshot neu zuweisen)
**Stand:** 2026-06-16
```js
var b = obj.bounds;            // Kopie!
b.x *= 2; b.y *= 2; b.width *= 2; b.height *= 2;
obj.bounds = b;                // zurückschreiben – sonst wirkungslos
obj.fontSize *= 2;
```

## Visuelles Nesting in einer View (Kind in Parent)
**Zweck:** Echte hierarchische Verschachtelung auf dem Canvas erzwingen.
**Stand:** 2026-06-16
```js
var parentDO = view.add(parentEl, x, y, w, h);
// Koordinaten sind RELATIV zur linken oberen Ecke des Parents:
var childDO  = parentDO.add(childEl, relX, relY, w, h);   // VERIFIZIERT (nicht .children().add!)
```

## CSV-Escaping (Semikolon, UTF-8 BOM)
**Stand:** 2026-06-16
```js
function esc(v){ var t = (v==null?"":String(v)).replace(/"/g,'""').replace(/\r?\n/g,' '); return '"'+t+'"'; }
var csv = "﻿" + rows.map(function(r){ return r.map(esc).join(";"); }).join("\r\n");
$.fs.writeFile(path, csv);
```

## Excel-Brücke über PowerShell (kein openpyxl in jArchi)
**Zweck:** XLSX schreiben/lesen, indem jArchi eine .ps1 erzeugt und via `ProcessBuilder`
PowerShell + Excel-COM aufruft (CSV ↔ XLSX). **Headless-Vorsicht:** funktioniert nur mit
installiertem Excel und ist Windows-spezifisch.
**Hinweise:**
- Beim Start eines Prozesses **stdout/stderr lesen**, bevor `process.waitFor()` aufgerufen wird —
  sonst Deadlock, sobald der Puffer voll ist.
- `.ps1` vorher mit `[System.Management.Automation.Language.Parser]::ParseFile(...)` prüfen
  (siehe error-log 2026-09-16).
- Zahlen, die Excel als Datum formatiert, kommen als OADate-Seriennummer/ISO-Datum zurück —
  Rückrechnung siehe error-log 2026-09-08.
**Stand:** 2026-06-16

## Sicherer Abbruch
**Stand:** 2026-06-16
```js
if (badCondition) { console.error("Grund"); exit(); }   // NIE throw zum Abbrechen!
```

## Regelbasiertes Styling (Design nach Typ/Specialization/Property)
**Zweck:** Elemente nach Typ/Specialization (modellweit) oder nach Property-Wert (Heatmap pro
View) einfärben. Alle Appearance-Properties sind setzbar (siehe api-cheatsheet „Style-/Appearance").
**Engine getestet:** beide, headless gegen ein Testmodell, Save→Reload-verifiziert. **Stand:** 2026-06-19
```js
// 1) NUR über objectRefs() stylen (find("element") = No-Op außer fillColor):
$(el).objectRefs().each(function(ref){ ref.fillColor=c; ref.lineColor=l; ref.fontColor=t; });
// 2) Styling ist pro Diagramm-Objekt/View -> für "eine View": objectRefs per View-Obj-ID filtern
var ids={}; $(view).find("element").each(function(d){ if(d.concept) ids[d.id]=true; });
$(concept).objectRefs().each(function(ref){ if(ids[ref.id]) ref.fillColor=c; });
// 3) Auto-Kontrast-Schrift: luminance(fill)<140 ? "#ffffff" : "#000000"
// 4) Heatmap: t=(v-min)/(max-min); 3-Stop mix(low,mid,high) per linearer Interpolation
```
**Hinweis:** Regeln als Map `TYPE_STYLES`/`SPEC_STYLES` (Specialization überschreibt Typ). Nicht
`model.save()` erzwingen — Nutzer prüft in GUI und speichert selbst (CONFIG.save für Headless).
Bei vielen Elementen `objectRefs()` NICHT pro Element aufrufen, sondern einmal einen Index bauen
(error-log 2026-09-17).

## Modellweites Farbsystem nach Ebene/Aspekt + Beziehungs-Strichart
**Zweck:** Ein verbindliches ArchiMate-Farbsystem (Ebenen × Aspektgruppen) modellweit anwenden;
Beziehungen einfarbig grau + Strichart/Stärke nach Typ; optional Heatmap-Modus nach Property.
**Engine getestet:** GraalJS, headless gegen ein Testmodell (534 Elemente, 627 Beziehungen),
Save→Reload + Archi-Re-Save verifiziert.
**Stand:** 2026-08-31
```js
// Typ -> {fillColor,lineColor} aus einer ASPECTS-Liste aufbauen (eine Quelle, DRY).
// Elemente: nur über objectRefs() stylen; fontColor fix dunkel (#1e1e1c).
// Beziehungen: lineColor + lineWidth via objectRefs(); lineStyle NICHT (No-Op) -> XML-Patch.
// Nach model.save(): patchArchimateXml(model.getPath(), connLineStyleById)
//   - <feature name="lineStyle" value="1|2"/> je <sourceConnection>
//   - <feature name="deriveElementLineColor" value="false"/> je <child DiagramObject lineColor=…>
```
**Hinweise:** `model.getPath()`/`model.path` liefern den Pfad auch headless. XML-Patches
idempotent halten (direkt-folgendes Alt-Feature ersetzen; verstreute `value="true"` entfernen).
Archi dedupt doppelte gleichnamige Features beim Speichern.

## Archi `.archimate` Style-XML — direktes Designen ohne jArchi
**Zweck:** `.archimate`-Datei direkt im XML stylen (z. B. um `deriveElementLineColor` zu setzen,
was jArchi 1.11.0 nicht kann). **Stand:** 2026-06-19, verifiziert via Python+lxml + jArchi-Read-Back
(Round-Trip alle 15 Felder OK).

Kodierung am `<child xsi:type="archimate:DiagramObject" archimateElement="id-…">`:
```
Attribute:  fillColor, lineColor, fontColor, lineWidth, textAlignment, textPosition,
            alpha(=opacity), type(=figureType), font(=SWT-FontData-String)
<feature>:  gradient, lineAlpha(=outlineOpacity), lineStyle, iconColor, deriveElementLineColor
Concept:    <element xsi:type="archimate:Capability" id=".." profiles="id-..">  (PascalCase-Typ)
Profile:    <profile name="My-Application" id="id-.." conceptType="ApplicationComponent"/>  (Modell-Root)
```
**Fallen:**
- `deriveElementLineColor` default `true` → ohne `<feature name="deriveElementLineColor" value="false"/>`
  bleibt jede gesetzte `lineColor` unsichtbar (Archi leitet aus Füllfarbe ab).
- **Font-String:** auf Windows entscheidet das **LOGFONT-Gewicht** (`lfWeight` 700/400) über Bold,
  NICHT der SWT-Style-Code an Index 3. Beim Umschreiben beide mitziehen, sonst liest jArchi „normal".
  Format: `1|Name|Size.0|StyleCode|WINDOWS|1|lfHeight|0|0|0|lfWeight|lfItalic|0|0|0|3|2|1|34|Name`.
- Typ-Mapping: XML PascalCase (`ApplicationComponent`) ↔ jArchi-kebab (`application-component`).

## Mehrfeld-Eingabedialog (SWT-Formular statt 5× window.prompt)
**Zweck:** In EINEM Popup mehrere Werte abfragen (Text + Zahlen), mit Validierung. jArchi hat
dafür keine API (`window.prompt` kann nur ein Feld) → SWT-Shell selbst bauen.
**Engine getestet:** GraalJS (skipDialog-Pfad headless); Dialog-Pfad = GUI-only, nicht headless testbar.
**Stand:** 2026-08-31
```js
var SWT=Java.type("org.eclipse.swt.SWT"), Display=Java.type("org.eclipse.swt.widgets.Display");
var Shell=Java.type("org.eclipse.swt.widgets.Shell"), Text=Java.type("org.eclipse.swt.widgets.Text");
if (!hasGui()) { /* headless: Defaults verwenden, KEIN Dialog */ }
var display = Display.getCurrent();               // ACHTUNG: headless NICHT null! (s. u.)
var shell = new Shell(display.getActiveShell(), SWT.DIALOG_TRIM | SWT.APPLICATION_MODAL);
shell.setLayout(new (Java.type("org.eclipse.swt.layout.GridLayout"))(2, false));
// ... Label + Text je Feld; Buttons OK/Abbrechen ...
btn.addListener(SWT.Selection, function(){ /* einsammeln + validieren */ result = {...}; shell.close(); });
shell.pack(); shell.open();
while (!shell.isDisposed()) { if (!display.readAndDispatch()) display.sleep(); }
```
**Hinweise:**
- ⚠️ **KORREKTUR 2026-09-07:** `Display.getCurrent()` liefert headless **NICHT `null`**, sondern ein
  echtes Display — der Guard `if (!Display.getCurrent())` greift nie, der Dialog wird headless
  wirklich geöffnet und blockiert (gemessen: 18,5 s bis Rückkehr). Headless stattdessen so erkennen:
  ```js
  function hasGui() {
      try { return !!Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning(); } catch (e) {}
      try {
          var app = java.lang.System.getProperty("eclipse.application");
          if (app && String(app).indexOf("commandline") >= 0) return false;
      } catch (e2) {}
      return (typeof shell !== "undefined");   // jArchi-Global 'shell' gibt es nur in der GUI
  }
  ```
  Siehe error-log 2026-09-07. Ein explizites `CONFIG.skipDialog` bleibt zusätzlich sinnvoll
  (Dialog auch in der GUI überspringen).
- Integer-Felder: `SWT.Verify`-Listener lässt nur `^-?\d*$` zu; harte Prüfung + Bereich beim OK.
- Float→Int: `shell.setLocation(Math.round(x), Math.round(y))` (GraalJS wirft sonst „lossy").
- Listener als reine JS-Funktion an `addListener(SWT.Selection, fn)` (Listener = Functional Interface).
- `finally { if (!shell.isDisposed()) shell.dispose(); }` — Fenster immer aufräumen.

## Rekursion über Modell-Beziehungen MIT Visited-Schutz
**Zweck:** Hierarchien (z. B. Composition) traversieren, ohne bei Zyklen/Self-Loops endlos zu
laufen. Reale Modelle enthalten solche Konstrukte (Self-Loops über Composition sind ArchiMate-valide
und kommen z. B. bei Meta-Elementen bewusst vor). Ohne Schutz → StackOverflow (headless still
verschluckt!).
**Stand:** 2026-06-16 — bewiesen via `tests/probe-composition-cycles.ajs` und
`tests/probe-guarded-traversal.ajs` gegen `tests/models/broken-test.archimate`
```js
var visited = {};
function walk(el, level) {
  if (visited[el.id]) return;          // Zyklus-/Doppelbesuch-Schutz
  visited[el.id] = true;
  el.prop("Level", String(level));     // (Number -> String!)
  $(el).outRels("composition-relationship").each(function(rel) {
    var c = rel.target;
    if (c && c.type === "capability") walk(c, level + 1);
  });
}
```
**Hinweis:** Reicht der Schutz pro Wurzel nicht (DAG mit Mehrfachpfaden), Visited bewusst pro
Lauf vs. pro Wurzel wählen; propagiert der Algorithmus den stärksten Wert, gehört der Schutz auf
den aktuellen **Pfad** statt global (error-log „var-Hoisting", zweiter Befund). Vor „fertig" eine
**Abschluss-Marke** loggen (siehe error-log „StackOverflow … verschluckt").
Zustandsvariablen (`visited`) **vor** der ersten Aufrufstelle zuweisen (Hoisting!).

## Skripte mit GUI-Dialogen headless testen (`window` stubben, Service-Layer direkt aufrufen)
**Zweck:** Skript-Suiten (z. B. Import↔Export einer Datei), deren `execute()`-Funktionen
`window.confirm/alert/promptOpenFile/promptSaveFile` direkt und ungegatet aufrufen, headless
verifizieren, ohne dass ein Dialog den Prozess blockiert.
**Engine getestet:** GraalJS, jArchi 1.11.0, headless (Modell nicht gespeichert). **Stand:** 2026-09-03
1. **`window` global überschreiben, bevor die Service-Skripte geladen werden:**
   ```js
   window = {
       alert: function(msg){ console.log("[alert] " + msg); },
       confirm: function(msg){ return true; },          // auto-OK, sonst Hänger headless
       promptOpenFile: function(){ return null; },
       promptSaveFile: function(){ return null; }
   };
   ```
2. **Service-Funktionen direkt aufrufen, Datei-Parsing überspringen**, wenn nur die Diff-/Apply-Logik
   interessiert: bereits geparste Records (`{propertyKey: value}`) von Hand bauen. Für den Export
   dagegen den **echten** Rundgang bis zur Datei laufen lassen (ein Dry-Run ruft die eigentliche
   Engine oft gar nicht auf) und die Datei zurücklesen.
3. **Lade-Reihenfolge beachten:** Module mit `if (typeof X === 'undefined') load(...)`-Guards erst
   laden, wenn ihre Abhängigkeiten schon da sind — sonst werden (evtl. falsche) Relativpfade
   erreicht.
4. **`java.io.tmpdir` hat unter Windows einen Trailing-Backslash** — Ausgabepfade mit
   `new (Java.type("java.io.File"))(tmpdir, "datei.xlsx").getAbsolutePath()` bauen statt per
   String-Konkatenation (sonst doppelter Separator → COM-`SaveAs` schlägt fehl).

## Roundtrip-Identifier: Schreib- und Leseseite aus EINER Quelle
**Zweck:** Bei jedem Export↔Import-Rundlauf über eine Kennung (z. B. `"Name <id>"`-Token in einer
Datei) erzeugt genau eine Funktion das Format und genau eine Funktion die Menge aller Identifier
eines Elements. Driften Export, Dropdown-/Auswahlliste und Import-Matching auseinander, wird beim
Reimport einer **unveränderten** Datei still gelöscht oder dupliziert (error-log 2026-09-04
„Roundtrip-Stabilität").
**Engine getestet:** GraalJS, jArchi 1.11.0, headless. **Stand:** 2026-09-04
```js
// alle Identifier, unter denen ein Element adressierbar ist (Reihenfolge = Anzeige-Priorität)
function conceptIdentifiers(c) {
    var ids = [];
    ["Contact.EMail", "Custom-ID"].forEach(function (k) { var v = c.prop(k); if (v) ids.push(String(v)); });
    ids.push(c.id);
    return ids;
}
// EINZIGE Formatfunktion — von Zellwert UND Auswahlliste benutzt
function formatRelationValue(c) {
    var ids = conceptIdentifiers(c);
    return (ids.length > 1) ? (c.name + " <" + ids[0] + ">") : c.name;
}
// "meint dieser Token dieses Element?" = Schnittmenge, nicht Gleichheit mit EINEM Identifier
function tokenMatches(tokenId, c) { return conceptIdentifiers(c).indexOf(tokenId) >= 0; }
```
**Hinweise:**
- Der Import-Parser behandelt die Klammern-Gruppe optional (`/^([^<]+)(?:\s*<([^>]*)>)?$/`), dann
  funktionieren alte und neue Formate nebeneinander.
- Warnungen in solchen Formatfunktionen deduplizieren (`warnOnce(key + ":" + c.id, msg)`) — sie
  werden je Element vielfach aufgerufen.
- **Verifikation:** Import → Export → Reimport derselben Datei; Relations-IDs vorher/nachher
  vergleichen (No-Op) und Elemente je Name zählen. Fixtures mit **allen** Identifier-Quellen
  gleichzeitig gesetzt.

## Relationship-Identifikation über `specialization` statt `name`
**Zweck:** Ein Feld hält mehrere Relationen, deren sichtbarer `rel.name` je nach Ziel variiert
(z. B. „User (Org)" vs. „User"). `r.name` taugt dann nicht mehr als Matching-/Dedup-Key. Lösung:
eine FIXE Relationship-Specialization als Identifikations-Anker; der Name bleibt kosmetisch.
**Engine getestet:** GraalJS, jArchi 1.11.0, headless (Export+Reimport-No-Op). **Stand:** 2026-09-04
```js
// Anlegen
var rel = model.createRelationship("serving-relationship", nameFor(target), target, el);
try { model.createSpecialization("User", "serving-relationship"); } catch (e) {}  // nicht idempotent
rel.specialization = "User";                 // NUR amerikanische Schreibweise auf Relationen!

// Wiederfinden (Richtung beachten: Element ist hier Ziel -> inRels)
var existing = $(el).inRels("serving-relationship").filter(function (r) {
    return r.specialization === "User";      // Boolean zurückgeben (GraalJS)
});
```
**Hinweis:** Import- und Exportseite müssen exakt dieselbe Matching-Regel benutzen. Bestehende
Relationen ohne die Specialization sind danach für den Matcher unsichtbar → ggf. migrieren.

## Specialization ist ein natives Attribut — Lese- und Schreibpfad müssen dieselbe Quelle bedienen
**Problem:** ArchiMate-Specializations existieren in jArchi als **natives** Concept-Attribut
(`el.specialization`). Gewachsene Skripte führen daneben oft eine Property gleicher Bedeutung.
Liest die eine Seite nativ und schreibt die andere nur die Property, verschwindet jede Änderung
still: der Import meldet Erfolg, der nächste Export zeigt wieder den alten Wert.

**Regel:** In **Lese- und Schreibpfad** dieselbe Quelle bedienen — und wenn eine Property als
sekundärer Matching-Key existiert, beide synchron halten:

```js
// lesen
oldVal = element.specialization || "";

// schreiben
try { model.createSpecialization(newVal, elementType); } catch (e) {}  // nicht idempotent
el.specialization = newVal ? newVal : null;                            // leeren mit null, nicht ""
el.prop("Specialization", newVal);                                     // optionaler Spiegel, synchron
```

**Fallen dahinter:** Ein Flag, das nur auf einer Seite berechnet wird (z. B. beim Kompilieren des
Export-Schemas), ist auf der anderen Seite immer `undefined` — der vorgesehene Zweig ist toter Code.
`element[propKey]` für einen Property-Key wie `"Info.Specialization"` ist immer `undefined`: ein
Property-Key ist kein JS-Attributname.

**Stand:** 2026-09-04

## Gemeinsame Bibliothek per `load()`
**Zweck:** Mehrere Skripte eines Ordners teilen sich Helfer, statt sie zu kopieren. jArchi kennt
kein `require`; das Modul-Werkzeug ist `load(pfad)` (beide Engines).
**Engine getestet:** GraalJS, headless. **Stand:** 2026-09-07
```js
// Bibliothek: EIN Global, Revealing-Module-IIFE
var MyLib = (function () { "use strict"; /* ... */ return { concept: concept, /* ... */ }; })();

// Einbindung in jedem Skript:
var SCRIPT_DIR = (typeof __DIR__ !== "undefined" && __DIR__) ? String(__DIR__) : "";
if (!SCRIPT_DIR) { console.error("Bitte aus der gespeicherten Datei starten."); exit(); }
if (typeof MyLib === "undefined") load(SCRIPT_DIR + "lib-my.ajs");
if (typeof MyLib === "undefined") { console.error("lib-my.ajs nicht geladen."); exit(); }
```
**Hinweise:**
- `__DIR__` endet **bereits** auf einen Pfadtrenner → `SCRIPT_DIR + "datei.ajs"`, nie `+ "/datei.ajs"`.
- `__DIR__` ist in der GUI bei einem **ungespeicherten** Editor-Puffer undefiniert → Guard zwingend.
- Ein falscher `load()`-Pfad bleibt **still**, wenn die Guard-Variable schon definiert ist → deshalb
  die **zweite** Prüfung nach dem `load()`.
- Keine Kopien derselben Skripte in einem zweiten Ordner (error-log 2026-09-07 „Nested View").

## Layout-Helfer: drei Regeln, die eine Bibliothek erzwingen sollte
**Zweck:** Die drei Fehler, die in Layout-Skripten immer wieder auftauchen, strukturell unmöglich machen.
**Engine getestet:** GraalJS, headless (Save→Reload-verifiziert). **Stand:** 2026-09-07
```js
// 1) EIN Platzierungsaufruf — kapselt absolut (View) vs. parent-relativ (Nesting)
function addTo(parent, el, x, y, w, h) { return parent.add(el, x, y, w, h); }
addTo(view,     el, absX, absY, w, h);   // Ebene 1
addTo(parentDO, el, relX, relY, w, h);   // ab Ebene 2 -> ECHTES Nesting
// niemals parentDO.children().add(...)  (existiert nicht)

// 2) Traversierung mit nicht abschaltbarem Visited-Set (+ maxDepth, Zähler für Zyklen-Abbrüche)

// 3) bounds ist ein Snapshot — setBounds schreibt zurück; null = Wert unverändert lassen
function setBounds(o, x, y, w, h) {
    var b = o.bounds;
    if (x != null) b.x = x; if (y != null) b.y = y;
    if (w != null) b.width = w; if (h != null) b.height = h;
    o.bounds = b;
}
```
**Hinweise:**
- **Headless-Test von selektionsbasierten Skripten:** Helfer wie `selectedElements(fallback)`
  nutzen die Selektion, wenn es eine gibt, und sonst einen konfigurierten Fallback (Selektor-String,
  ID-Array, View-Name oder Funktion). Damit werden Skripte headless testbar, ohne ihre
  GUI-Bedienung zu ändern.
- **Abschluss-Marke `=== fertig ===`** in jedem Skript: headless ist sie der einzige Beleg, dass
  kein StackOverflow passiert ist — der liefert ebenfalls Exit 0 mit leerem stderr.
- **Koordinatensysteme:** `bounds` eines verschachtelten Objekts sind **parent-relativ**. Objekte
  mit verschiedenen Eltern dürfen nicht gemeinsam ausgerichtet werden;
  `$(diagramObject).parent()` liefert das Elternobjekt (bzw. die View) und taugt zur Prüfung.

## Selektions-Scope auflösen (Modell / Ordner rekursiv / View / Einzelauswahl)
**Zweck:** Ein Skript soll genau das bearbeiten, was der Nutzer im Model-Tree bzw. in einer View
markiert hat — und headless (leere Selektion) trotzdem sinnvoll laufen.
**Engine getestet:** GraalJS, jArchi 1.11.0, **headless verifiziert** gegen
`tests/models/broken-test.archimate` (53/53 Assertions).
**Stand:** 2026-09-15
```js
function conceptOf(o) { return (o && o.concept) ? o.concept : o; }
var IGNORED = ["archimate-model","folder","archimate-diagram-model","canvas-model",
               "sketch-model","diagram-model-note","diagram-model-group","diagram-model-reference"];

// Ordner REKURSIV: children() liefert Concepts UND Unterordner (type === "folder").
// NICHT $(folder).find("element") verwenden - das liefert auch Diagramm-Objekte und
// zieht Concepts aus Views ausserhalb des Ordners mit hinein.
function collectFolder(folder, add, visited) {
    if (!folder || !folder.id || visited[folder.id]) return;
    visited[folder.id] = true;                       // Visited-Set: Pflicht bei jeder Rekursion
    $(folder).children().each(function (child) {
        if (child.type === "folder") collectFolder(child, add, visited);
        else add(child);
    });
}

$(selection).each(function (o) {
    if (o.type === "archimate-model" || (MODEL_ID && o.id === MODEL_ID)) { /* ganzes Modell */ }
    else if (o.type === "folder")                  collectFolder(o, add, {});
    else if (o.type === "archimate-diagram-model") { $(o).find("element").each(add);
                                                     $(o).find("relationship").each(add); }
    else                                           add(o);   // Element/Relation, Tree ODER Canvas
});
```
**Verifizierte Fakten (headless, 1.11.0):**
- `$(selection).size() === 0` headless → Fallback auf das ganze Modell **mit WARN-Zeile**
  (Golden Rule: niemals auf `selection` verlassen).
- **Modellknoten:** `model.type === "archimate-model"` UND `$(model).first().id === model.id` —
  **beide** Erkennungswege gelten; `$(model)` ist headless als Test-Ersatz für die Tree-Selektion nutzbar.
- **Ordner:** `$(folder).children()` funktioniert auf dem Folder-Proxy und liefert Unterordner als
  Einträge mit `type === "folder"` → Rekursion. `folder.createFolder(name)` und `folder.add(concept)`
  (= verschieben) existieren; `model.createFolder` existiert **nicht**. `$("folder")` liefert auch
  verschachtelte Unterordner.
- **Dedupe über `conceptOf(o).id`** ist Pflicht: dasselbe Concept ist über Ordner + Canvas-Objekt +
  View doppelt erreichbar.
- **Relation erkennen** ohne Typliste: `c.source !== undefined && c.target !== undefined`.
- Ein Folder-Proxy hat **kein** `.concept` (`undefined`) → `conceptOf()` gibt ihn unverändert
  zurück, deshalb zusätzlich die `IGNORED`-Typliste.

## Selektionsabhängiges Skript headless testbar machen (`SCOPE_OVERRIDE` + `load()`)
**Zweck:** GUI-Selektion ist headless nicht simulierbar — aber die Scope-Auflösung ist es, wenn
die Quelle der Selektion eine einzige, überschreibbare Stelle ist.
**Engine getestet:** GraalJS, headless verifiziert (2026-09-15).
```js
// Im Produktivskript (eine Zeile, keine weitere Test-Logik):
var scopeSource = (typeof SCOPE_OVERRIDE !== "undefined" && SCOPE_OVERRIDE) ? SCOPE_OVERRIDE : $(selection);

// Im Probe-Skript:
var SCOPE_OVERRIDE = null;                       // deklariert => Probe-Modus, null => Fallback-Pfad
function run(ov) { SCOPE_OVERRIDE = ov; load(__DIR__ + "pfad/zum/skript.ajs"); return RESULT; }
run($("folder").filter(function(f){ return f.name === "Application"; }));
```
**Hinweise:**
- `load()` teilt den globalen Scope: Top-Level-`var` der Probe sind im geladenen Skript sichtbar,
  und das geladene Skript kann sein Ergebnis über ein globales `var RESULT = ...` zurückgeben.
  Mehrfaches `load()` desselben Skripts im selben Lauf funktioniert (jedes Mal neu ausgewertet).
- `console.clear()` im Produktivskript an `typeof SCOPE_OVERRIDE === "undefined"` koppeln, sonst
  löscht jeder Lauf die Probe-Ausgabe (GUI).
- Der Override darf Collection **oder** Array sein, wenn `each`/`forEach` und `size`/`length`
  abgefragt werden.

## Bootstrap: `load()` in einer IIFE definiert trotzdem Globals
**Zweck:** Ein Skript an eine gemeinsame Logger-/Config-Kette hängen, ohne in der GUI an einem
ungespeicherten Editorpuffer zu zerschellen und ohne bei fehlender Bibliothek stumm zu sterben.
**Engine getestet:** GraalJS (jArchi 1.11.0), headless verifiziert 2026-09-15
**Stand:** 2026-09-15

```js
(function () {
    var dir = (typeof __DIR__ !== "undefined" && __DIR__) ? String(__DIR__) : "";
    // config VOR logger: der Logger deklariert sonst seinen eigenen
    // GLOBAL_CONFIG-Fallback und ueberschattet damit logLevel/isDryRun.
    if (typeof GLOBAL_CONFIG === 'undefined') { try { load(dir + "lib/config-global.ajs"); } catch (e) {} }
    if (typeof Logger === 'undefined') { try { load(dir + "lib/util-logger.ajs"); } catch (e) {} }
})();
if (typeof Logger === 'undefined') {
    var Logger = { log: function (level, message) { console.log("[" + level + "] " + message); } };
    Logger.log("WARN", "util-logger.ajs nicht geladen - Inline-Fallback aktiv.");
}
```
**Hinweise:**
- **VERIFIZIERT:** `load()` aus einem Funktions-Scope heraus definiert die Variablen des
  geladenen Skripts trotzdem **global** — der `var Logger` aus der Bibliothek ist nach der
  IIFE sichtbar. Bewiesen dadurch, dass die Fallback-WARN-Zeile im Headless-Lauf **nicht**
  erscheint.
- **Reihenfolge ist keine Kosmetik.** Zuerst den Logger zu laden macht `isDryRun` dauerhaft
  `false`, weil dessen Fallback `GLOBAL_CONFIG` belegt und der `typeof`-Guard danach nicht mehr
  greift. Der Fehler ist still — der Dry-Run schreibt einfach.
- `__DIR__` nie roh anfassen (error-log 2026-06-19), aber auch der `try/catch` ist nötig: ohne
  ihn bricht ein fehlgeschlagener `load()` das ganze Skript ab, statt in den Fallback zu laufen.
- `tools/lint-std-conformance.ps1` prüft diese Konventionen mechanisch.

## Dialog nur in der GUI zeigen, headless überspringen
**Zweck:** Ein destruktives Skript behält seine Sicherheitsabfrage in der GUI und wird trotzdem
headless testbar (Golden Rule: jeder Dialog hängt die CLI bis zum Timeout).
**Engine getestet:** GraalJS (jArchi 1.11.0), headless verifiziert 2026-09-15
**Stand:** 2026-09-15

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
**Hinweise:**
- `PlatformUI.isWorkbenchRunning()` ist headless `false` (api-cheatsheet) — im Gegensatz zu
  `Display.getCurrent()`, das ein Objekt liefert und **nicht** als Headless-Test taugt.
- Damit wurden mehrere Lösch-/Bereinigungsskripte erstmals headless lauffähig (vorher
  blockierte der `confirm`).
- `GLOBAL_CONFIG.isDryRun` bleibt die Wahrheit; der Dialog kann nur **zusätzlich** bremsen,
  nie einen Dry-Run in einen Produktivlauf verwandeln.

## Dry-Run, der nicht lügt: Overlay statt „einfach nicht schreiben"
**Zweck:** Bei Skripten, die ihren **eigenen** geschriebenen Wert wieder auslesen (Propagation
entlang von Beziehungen), verfälscht ein bloßes „Schreiben überspringen" das Ergebnis.
**Engine getestet:** GraalJS (jArchi 1.11.0)
**Stand:** 2026-09-15

```js
var simulated = {};                                   // id -> Wert, den ein echter Lauf schriebe
function readVal(e) {
    if (isDryRun && Object.prototype.hasOwnProperty.call(simulated, e.id)) return simulated[e.id];
    return e.prop(KEY);
}
function writeVal(e, v) {
    if (isDryRun) { simulated[e.id] = v; return; }
    e.prop(KEY, v, false);
}
```
**Hinweise:**
- Ohne Overlay sieht der Vergleich im Dry-Run immer den **alten** Wert, die Bedingung
  „ist der Zielwert stärker?" ist dauerhaft wahr, und der Zähler meldet ein Vielfaches der
  echten Änderungen (aufgetreten bei einer Propagation entlang `serving`-Ketten).
- Faustregel: Dry-Run ohne Overlay reicht nur, solange das Skript seinen eigenen Schreibwert
  **nicht** wieder liest.

## EMF-Objekt hinter einem Proxy (Reflection) — z. B. DiagramModelImage anlegen
**Zweck:** Objekte/Features, die die jArchi-Proxy-API nicht anbietet (hier: ein `DiagramModelImage`
auf einer View, das `createObject` nicht kennt), mit Archis **eigener** Fabrik erzeugen, damit die
gespeicherte Datei exakt dem GUI-Verhalten entspricht.
**Engine getestet:** GraalJS (jArchi 1.12.0, Archi 5.10.0), headless. Save → Reload verifiziert.
**Stand:** 2026-10-14 (`tests/build-fixture-specializations.ajs`)

```js
var EObjectProxy = Java.type("com.archimatetool.script.dom.model.EObjectProxy");
var getEObject = EObjectProxy.class.getDeclaredMethod("getEObject");   // protected
getEObject.setAccessible(true);
var viewEO = getEObject.invoke(view);                                     // IArchimateDiagramModel

var Factory = Java.type("com.archimatetool.editor.diagram.ArchimateDiagramModelFactory");
var Pkg = Java.type("com.archimatetool.model.IArchimatePackage");
var dmi = new Factory(Pkg.eINSTANCE.getDiagramModelImage()).getNewObject(); // Palette-Defaults, 200x150
dmi.setBounds(700, 40, dmi.getBounds().getWidth(), dmi.getBounds().getHeight());
dmi.setImagePath(m.createImage(pngPath).path);                           // Bild im ArchiveManager
viewEO.getChildren().add(dmi);
m.save(target);
```
**Hinweise:**
- Direkter Aufruf `proxy.getEObject()` scheitert (`Unknown identifier`, protected); über
  `Class.getDeclaredMethod` + `setAccessible(true)` geht es (OSGi-Bundles sind keine JPMS-Module).
- Änderungen am EObject laufen **am CommandStack vorbei** (kein Undo, keine jArchi-Prüfungen wie
  Gültigkeit von Relationen). Nur für Fixtures/Orakel verwenden, nicht in Nutzer-Skripten.
- Zurück zum Proxy: `$(eObject)` braucht ein *current model*; in selbst ladenden Skripten das Modell
  neu laden (`$.model.load(target)`) und über `m.find(...)`/`$(view).find()` suchen.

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
  var viewer = DiagramUtils.createViewer(getEO(view), shell);   // getEO: "EMF-Objekt hinter einem Proxy"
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
var validator = V.getConstructor(IArchimateModel.class).newInstance(getEO(model)); // getEO: "EMF-Objekt hinter einem Proxy"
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
- `getEO`: section "EMF-Objekt hinter einem Proxy" above. Read-only; works on a live, unsaved model.
- The statics only judge the end *types*. In the editor an end must also be a `NodeEditPart`: figures and ArchiMate
  connections are, plain connections are not (error-log 2026-10-15 "Conn-from-conn oracle").
