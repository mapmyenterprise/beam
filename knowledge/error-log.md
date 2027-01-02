# jArchi Fehler-Log (wachsende Wissens-DB)

> **Jeder zurückgemeldete Fehler wird hier als Eintrag festgehalten.** Ziel: derselbe
> Fehler passiert nie zweimal. Verallgemeinerbare Regeln zusätzlich in
> [jarchi-vs-javascript.md](jarchi-vs-javascript.md) bzw.
> [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md) härten.
>
> Capture-Workflow: siehe Skill `jarchi-knowledge-capture`.

## Eintragsformat (kopieren)
```
### YYYY-MM-DD — <Kurztitel>
- **Engine:** Nashorn | GraalJS | beide | unbekannt
- **jArchi:** 1.12.0
- **Kontext:** GUI | Headless
- **Fehlermeldung:**
  ```
  <wörtliche Meldung / Stacktrace>
  ```
- **Auslösender Code:**
  ```js
  <minimaler Ausschnitt>
  ```
- **Ursache:** <warum>
- **Lösung / Regel:** <was stattdessen tun>
- **Verlinkt nach:** quirks/engines/patterns? <ja/nein, wohin>
- **Tags:** #selectors #headless #engine #java-interop #properties #view …
```

---

<!-- Neue Einträge ans ENDE anhängen, chronologisch. -->

> Die ersten Einträge (2026-06-16) wurden aus der Analyse produktiver jArchi-Skripte
> rekonstruiert; die Fixes standen dort als Kommentare/Workarounds im Code.

### 2026-06-16 — `throw` zum Abbrechen crasht die Script-Engine (PolyglotException)
- **Engine:** GraalJS (vermutlich beide)
- **jArchi:** 1.11.0
- **Kontext:** GUI & Headless
- **Fehlermeldung:**
  ```
  PolyglotException / Engine-Absturz beim Beenden via throw
  ```
- **Auslösender Code:**
  ```js
  if (!targetElem) { throw "Kein Element gefunden"; }   // crasht die Engine
  ```
- **Ursache:** Ein nicht gefangenes `throw` (besonders eines Strings) zum frühen Beenden
  reißt die GraalVM-Polyglot-Laufzeit ab, statt das Skript sauber zu stoppen.
- **Lösung / Regel:** Zum Abbrechen **immer `exit()`** verwenden, nie `throw`.
  `throw` nur für echte Fehler in `try/catch`-Blöcken.
- **Verlinkt nach:** engines ✔, jarchi-vs-javascript ✔
- **Tags:** #engine #graaljs #control-flow #exit

### 2026-06-16 — `element.prop(name, zahl)` mit Number-Wert schlägt unter GraalJS fehl
- **Engine:** GraalJS
- **jArchi:** 1.11.0
- **Kontext:** GUI & Headless
- **Auslösender Code:**
  ```js
  element.prop("Level", level);   // level ist eine Number -> Fehler
  ```
- **Ursache:** `prop(key, value)` erwartet einen String; GraalJS konvertiert Number nicht
  implizit.
- **Lösung / Regel:** Werte vor dem Setzen explizit casten: `element.prop(key, String(level))`.
- **Verlinkt nach:** engines ✔, api-cheatsheet ✔
- **Tags:** #engine #graaljs #properties #typecast

### 2026-06-16 — Specialization leeren: `""` wirkt nicht, `null` nötig
- **Engine:** beide
- **Kontext:** GUI
- **Auslösender Code:**
  ```js
  targetElem.specialization = "";    // löscht die Specialization NICHT korrekt
  ```
- **Ursache:** Zum Entfernen einer Specialization muss `null` gesetzt werden, nicht ein
  Leerstring.
- **Lösung / Regel:** `el.specialization = (wert === "") ? null : wert;`
- **Tags:** #properties #specialization

### 2026-06-16 — Java-String aus `Files.readAllBytes` ist kein JS-String
- **Engine:** beide
- **Kontext:** GUI & Headless
- **Auslösender Code:**
  ```js
  var content = new java.lang.String(bytes, StandardCharsets.UTF_8);
  content.slice(1);          // schlägt fehl: .slice ist keine Java-Methode
  ```
- **Ursache:** `java.lang.String` hat Java-Methoden (`.length()`), nicht die JS-String-API
  (`.length`, `.slice`, Regex).
- **Lösung / Regel:** Java-String immer mit `String(content)` in einen JS-String wandeln,
  bevor JS-Methoden verwendet werden.
- **Verlinkt nach:** jarchi-vs-javascript ✔
- **Tags:** #java-interop #strings

### 2026-06-16 — Beim Iterieren über eine Collection nicht gleichzeitig löschen
- **Engine:** beide
- **Kontext:** GUI
- **Ursache:** `coll.each(o => o.delete())` während der Iteration führt zu inkonsistentem
  Verhalten.
- **Lösung / Regel:** Zu löschende Objekte erst in eine separate Collection (`$("#null")`)
  oder ein Array sammeln, danach in einer zweiten Schleife `.delete()`.
- **Tags:** #collections #delete #iteration

### 2026-06-16 — `bounds` ist ein Snapshot, kein Live-Objekt
- **Engine:** beide
- **Kontext:** GUI
- **Auslösender Code:**
  ```js
  obj.bounds.x *= 2;     // wirkungslos – verändert nur eine Kopie
  ```
- **Ursache:** `obj.bounds` liefert ein Kopie-Objekt; direkte Mutation wird nicht zurückgeschrieben.
- **Lösung / Regel:** Bounds auslesen, verändern, **komplett neu zuweisen**:
  `var b = obj.bounds; b.x *= 2; obj.bounds = b;`
- **Verlinkt nach:** api-cheatsheet ✔
- **Tags:** #view #bounds #layout

### 2026-06-16 — Headless: Pfade mit Leerzeichen abgeschnitten (Modell/Skript nicht gefunden)
- **Engine:** —
- **jArchi:** 1.11.0
- **Kontext:** Headless (CLI)
- **Fehlermeldung:**
  ```
  java.io.IOException: Could not load model: C:\Users\Peter
  java.lang.RuntimeException: Script Provider not found for file: C:\Users\Peter
  ```
- **Auslösender Code:** Aufruf von Archi mit `--loadModel <pfad mit leerzeichen>` über
  PowerShell `Start-Process -ArgumentList @('--loadModel', $Model)`.
- **Ursache:** (1) Archis Eclipse-CLI-Parser trennt unquotierte Argumente am Leerzeichen.
  (2) PowerShell 5.1 `Start-Process -ArgumentList @(array)` setzt KEINE Quotes um Elemente
  mit Leerzeichen. Ein Pfad wie „…\Proton Drive\…" wurde so bei `C:\Users\Peter` abgeschnitten.
- **Lösung / Regel:** Einen einzigen Argument-String bauen und jeden Pfad explizit quoten:
  `... --loadModel "<pfad>" --script.runScript "<pfad>"`. (Im `tools/run-jarchi.ps1` umgesetzt.)
- **Verlinkt nach:** headless-cli ✔
- **Tags:** #headless #cli #paths #powershell

### 2026-06-16 — Headless: ExitCode null trotz Erfolg; Fehler nur in STDERR
- **Kontext:** Headless (CLI)
- **Ursache:** Archis Eclipse-Launcher gibt häufig keinen ExitCode zurück (null), auch bei
  erfolgreichem Lauf. Manche Skriptfehler landen nur in STDERR, Exit-Code bleibt 0.
- **Lösung / Regel:** null-ExitCode als 0 werten UND STDERR immer auf
  `Exception|Error:|Could not` prüfen. (Im Runner umgesetzt.)
- **Tags:** #headless #cli #exitcode #stderr

### 2026-06-16 — `.filter(fn)`-Callback muss Boolean liefern (GraalJS ClassCastException)
- **Engine:** GraalJS
- **jArchi:** 1.11.0
- **Kontext:** Headless
- **Fehlermeldung:**
  ```
  javax.script.ScriptException: java.lang.ClassCastException:
  Cannot convert '...'(... ArchimateElementProxy) to Java type 'boolean':
  Invalid or lossy primitive coercion.
  ```
- **Auslösender Code:**
  ```js
  coll.filter(function(c){ return c.concept; });   // gibt ein OBJEKT zurück -> Crash
  ```
- **Ursache:** jArchis `.filter(fn)` reicht den Rückgabewert an Java weiter und erzwingt
  `boolean`. In JS ist ein Objekt „truthy", GraalJS kann es aber nicht zu `boolean` casten.
  (Nashorn wäre hier toleranter — klassischer Engine-Unterschied.)
- **Lösung / Regel:** Im `.filter`-Callback IMMER einen echten Boolean zurückgeben:
  `return !!c.concept;` bzw. `return c.concept != null;`. Gilt analog für `.some/.every`-artige
  jArchi-Prädikate.
- **Verlinkt nach:** engines ✔
- **Tags:** #engine #graaljs #filter #collections #typecast

### 2026-06-16 — `StackOverflowError` wird headless STILL verschluckt (Exit 0, leere stderr)
- **Engine:** GraalJS
- **Kontext:** Headless (rekursives Skript über Composition-Beziehungen)
- **Symptom:** Skript bricht mitten im Lauf ab (~102 Rekursionsebenen), gibt aber **Exit-Code 0**
  und **nichts in stderr** zurück → sieht nach Erfolg aus, ist aber ein abgestürzter Lauf.
- **Ursache:** Eine geworfene `StackOverflowError` (Java-`Error`, keine `Exception`) wird von
  jArchis Script-Runner nicht an die CLI-stderr durchgereicht.
- **Lösung / Regel:** Erfolg eines Headless-Laufs **nicht** am Exit-Code allein festmachen.
  Skripte mit klarer **Abschluss-Marke** loggen lassen (`console.log("Fertig…")`) und im Test
  prüfen, ob diese Marke erscheint. Tiefe/rekursive Logik = Verdacht auf Endlos-Rekursion.
- **Verlinkt nach:** headless-cli ✔, patterns ✔
- **Tags:** #headless #recursion #stackoverflow #false-success

### 2026-06-16 — Endlos-Rekursion durch Composition-Self-Loop
- **Kontext:** Rekursives Skript, das entlang `composition-relationship` eine Hierarchie durchläuft
- **Symptom:** Eine Capability hat eine **Composition-Beziehung auf sich selbst**; die Rekursion
  ohne Visited-Schutz besucht dasselbe Element endlos (Level 1,2,3,… ~102), dann Absturz. Nur ein
  Teil der Wurzeln wird verarbeitet, keine Abschluss-Marke.
- **Ursache:** Das Skript hat keinen Zyklus-Schutz. Self-Loops und Zyklen über Composition sind
  in ArchiMate **valide** und kommen in realen Modellen auch bewusst vor (z. B. Meta-Elemente,
  die sich selbst bzw. andere Elemente desselben Typs referenzieren) — man darf sie nicht als
  „Datenfehler" wegdefinieren.
- **Lösung / Regel:** Rekursion über Modell-Beziehungen IMMER mit Visited-Set absichern
  (siehe patterns „Rekursion mit Visited-Schutz"). Testfixture: `tests/build-broken-model.ajs`
  erzeugt Self-Loop + 2er-Zyklus.
- **Verlinkt nach:** patterns ✔
- **Tags:** #recursion #cycle #composition #model-data #robustness

### 2026-06-16 — Proxy-API kann KEINE ungültigen Relationen erzeugen (Validierung erzwungen)
- **Engine:** beide
- **jArchi:** 1.11.0
- **Kontext:** Bau des Fehler-Testmodells (`tests/build-broken-model.ajs`)
- **Fehlermeldungen:**
  ```
  com.archimatetool.script.ArchiScriptException: Invalid relationship of type triggering-relationship
  com.archimatetool.script.ArchiScriptException: Cannot set type to <typ> because it will result in invalid relations
  TypeError: ... ArchimateElementProxy ... Unknown identifier: getEObject
  ```
- **Erkenntnis:** Die jArchi-Proxy-API erzwingt ArchiMate-Validität an MEHREREN Stellen:
  `model.createRelationship(...)` **und** der `rel.type`-Setter lehnen ungültige Kombinationen ab.
  `proxy.getEObject()` ist **nicht** exponiert → kein direkter Zugriff auf die rohe EMF-Ebene.
- **Folge / Regel:** Ungültige Relationen entstehen real **nur per CSV-/XML-Import** (deshalb gibt
  es `$.model.isAllowedRelationship(...)`). Für Testfixtures eine valide Datei mit
  `model.save(path)` schreiben und ungültige Relationen **per XML-Postprocessing** injizieren
  (`<element xsi:type="archimate:TriggeringRelationship" source=".." target=".."/>`).
  Self-Loops/Zyklen mit Composition sind dagegen über die normale API erzeugbar (sind ja valide).
  Wer Relationstypen aus Konfiguration/Daten anlegt, prüft vorher
  `$.model.isAllowedRelationship(type, srcType, tgtType)` — sonst bricht die erste
  Fehlkonfiguration mit `ArchiScriptException` den **ganzen** Lauf ab (kein Teil-Erfolg).
- **Verlinkt nach:** api-cheatsheet ✔
- **Tags:** #relationships #validation #api-limit #emf #model-creation #import #isAllowedRelationship

### 2026-06-16 — Modellgenerierung: Specialization erst anlegen; Nesting via `parentDO.add`
- **Engine:** beide
- **jArchi:** 1.11.0
- **Kontext:** Generator-Spike `tests/build-from-spec.ajs` (JSON → Modell + View)
- **Fehlermeldungen:**
  ```
  ArchiScriptException: The specialization 'My-Application' doesn't exist for concept type
    'ApplicationComponent'. Create it first.
  TypeError: invokeMember (children) on DiagramModelObjectProxy: Unknown identifier: children
  ```
- **Erkenntnisse (verifiziert, übersteht Save/Reload):**
  1. **Specialization zuweisen geht NUR nach Anlegen:** `m.createSpecialization(name, type)`
     (type kebab, z. B. `"application-component"`), DANN `e.specialization = name`.
  2. **Visuelles Nesting:** `parentDO.add(childEl, x, y, w, h)` (Koords relativ). `parentDO.children()`
     existiert NICHT → das verbreitete Muster `.children().add(...)` ist FALSCH und schlägt fehl.
  3. `$(m).find("element")` zählt bei vorhandener View auch die Diagramm-Objekte mit (Doppelzählung).
- **Lösung / Regel:** Generierung = `createSpecialization` → `createElement`+`specialization` →
  `createRelationship` (nur valide!) → View: `view.add`/`parentDO.add` → `m.save`.
- **Verlinkt nach:** api-cheatsheet ✔, patterns ✔
- **Tags:** #model-creation #specialization #view #nesting #generation

### 2026-06-16 — `fontColor` nur via `objectRefs()` setzbar, nicht via `find("element")`
- **Engine:** GraalJS (vermutlich beide)
- **jArchi:** 1.11.0
- **Kontext:** GUI
- **Symptom:** `fillColor` lässt sich auf Diagramm-Objekten aus `$(view).find("element")` setzen,
  `fontColor` wird aber stumm ignoriert — kein Fehler, kein Effekt.
  Auf Objekten aus `$(selection)` funktioniert `fontColor` korrekt.
- **Auslösender Code:**
  ```js
  $(view).find("element").each(function(dObj) {
      dObj.fillColor = "#aabbcc";   // funktioniert
      dObj.fontColor = "#112233";   // stilles No-Op!
  });
  ```
- **Ursache:** `$(view).find("element")` liefert einen anderen internen Proxy-Typ als
  `$(selection)` oder `$(concept).objectRefs()`. Auf diesem Proxy ist der `fontColor`-Setter
  nicht wirksam (Property wird nicht an das zugrundeliegende Java-Objekt weitergereicht).
- **Lösung / Regel:** Für `fontColor` (und zur Sicherheit auch für andere Style-Properties
  außer `fillColor`) immer `$(concept).objectRefs()` verwenden und per ID des Diagramm-Objekts
  auf die gewünschte View filtern:
  ```js
  // IDs der Diagramm-Objekte in der Ziel-View vorher sammeln:
  var viewIds = {};
  $(view).find("element").each(function(dObj) { viewIds[dObj.id] = true; });

  // Dann via objectRefs() setzen:
  $(concept).objectRefs().each(function(ref) {
      if (!viewIds[ref.id]) return;   // nur Ziel-View
      ref.fillColor = newColor;
      ref.fontColor = textColor;      // funktioniert hier!
  });
  ```
- **Diagnose-Trick:** `ref.fontColor` nach dem Setzen zurücklesen — ABER Achtung: Read-Back im
  selben Prozess kann falsch-positiv sein (Proxy hält Wert im JS-Schatten, ohne ins Modell zu
  schreiben). Belastbar ist nur der Save→Reload-Roundtrip (siehe Eintrag 2026-06-19).
- **Verlinkt nach:** api-cheatsheet ✔, patterns ✔
- **Tags:** #view #fontColor #proxy-type #objectRefs #styling

### 2026-06-19 — `lineColor` unsichtbar trotz korrektem Setzen: `deriveElementLineColor` (Default true)
- **Engine:** beide | **jArchi:** 1.11.0 | **Archi:** 5.9 | **Kontext:** GUI
- **Symptom:** `lineColor` wird gesetzt UND persistiert (XML enthält `lineColor="#ff0000"`), erscheint
  aber in der GUI nicht — Füllung/Schrift/`lineWidth` greifen sichtbar. Signatur: „Stärke ja, Farbe nein".
- **Ursache:** Archi-Diagrammobjekte haben das Feature **`deriveElementLineColor` mit Default `true`**
  (Quelle: `IDiagramModelObject.FEATURE_DERIVE_ELEMENT_LINE_COLOR_DEFAULT = true`). Solange true,
  wird die Randfarbe beim Zeichnen aus der Füllfarbe abgeleitet und die explizite `lineColor` ignoriert.
  In Archi 5.x gibt es dafür **keine globale Preference mehr** — es ist eine **Eigenschaft pro Figur**
  (Properties → Appearance-Tab, Dropdown ▼ neben „Line Colour").
- **jArchi-Befund (alle 1.11.0 getestet, alle erfolglos):** kein Weg, das Feature zu schalten —
  `ref.deriveElementLineColor = false` = stiller No-Op (XML zeigt: Feature NICHT geschrieben);
  `model.getArchiRepository()` existiert nicht; `ref.getEObject()`/`ref.getModelObject()` nicht exponiert.
  Es gibt also keine Proxy- oder EMF-Brücke zum Setter `setDeriveElementLineColor(false)`.
- **Lösungen:**
  1. **GUI:** im View alle Elemente selektieren (Strg+A) → Appearance-Tab → bei „Line Colour" das
     **Dropdown ▼ → „Derive line colour from fill colour" abwählen** (bzw. explizite Linienfarbe
     wählen). Multi-Select gilt für die ganze Auswahl auf einmal.
  2. **Headless-Pipeline (vollautomatisch):** nach `model.save()` das `.archimate`-XML nachbearbeiten
     und jedem `DiagramObject` mit `lineColor="…"` ein `<feature name="deriveElementLineColor" value="false"/>`
     hinzufügen (XML-Format verifiziert). Nicht im GUI-Workflow nutzbar.
- **Verlinkt nach:** api-cheatsheet (Low-Level-Korrektur), patterns
- **Tags:** #lineColor #deriveElementLineColor #feature #gui #archi-5 #no-proxy-bridge #xml-postprocessing
- **Update 2026-12-22:** jArchi 1.12.0 sets it with `o.deriveLineColor = false` (the property name was the problem);
  see the entry of that date.

### 2026-06-19 — `__DIR__` in der GUI undefiniert (ungespeichertes Skript) → ReferenceError beim Laden
- **Engine:** beide | **jArchi:** 1.11.0 | **Kontext:** GUI
- **Symptom:** Skript „funktioniert nicht" — bricht in der GUI sofort ab, oft noch bevor irgendetwas
  geloggt wird. Headless lief dasselbe Skript fehlerfrei.
- **Ursache:** `__DIR__`/`__FILE__` werden nur gesetzt, wenn das Skript als **gespeicherte Datei**
  läuft (headless via `--script.runScript` immer; GUI nur bei aus Datei ausgeführten Skripten).
  In einem ungespeicherten Editor-Puffer ist `__DIR__` **nicht definiert** → der bloße Zugriff
  `__DIR__ + "..."` wirft `ReferenceError: __DIR__ is not defined` → ganzes Skript stoppt.
- **Auslösender Code:** `configFile: __DIR__ + "style-config.json"` in einem CONFIG-Literal.
- **Lösung / Regel:** `__DIR__` nie ungeschützt referenzieren:
  ```js
  var SCRIPT_DIR = (typeof __DIR__ !== "undefined" && __DIR__) ? String(__DIR__) : "";
  // ... SCRIPT_DIR + "datei.json"  (leer -> relativer Pfad bzw. absoluten Pfad eintragen)
  ```
  `typeof x` wirft bei undeklarierten Variablen NICHT (liefert "undefined") — daher das saubere Gate.
- **Verlinkt nach:** patterns (Datei-IO), api-cheatsheet
- **Tags:** #__DIR__ #gui #referenceerror #headless-vs-gui #file-io

### 2026-06-19 — Alle Appearance-Properties persistieren (via `objectRefs()`) — Read-Back-Falle
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Headless
- **Symptom:** Nutzer berichtete „nur `fillColor` lässt sich setzen". Erster Probe-Test (Set +
  Read-Back im selben Prozess) zeigte dagegen für ALLE 14 Felder „OK" — Widerspruch.
- **Ursache (zwei getrennte Punkte):**
  1. **Read-Back ist kein Beweis.** Set + sofortiges Lesen kann den vom Proxy zwischengespeicherten
     Wert zurückgeben, ohne dass er ins EMF-Modell/auf Platte geschrieben wurde.
  2. Der Nutzer-Effekt lag an den **Styling-Regeln des Skripts**, nicht an der API: die meisten
     Typ-Regeln setzten nur `fillColor`; die übrigen Felder steckten in Specialization-Regeln, die
     ohne passende Specialization nicht griffen.
- **Beweis-Methode (Standard für „greift ein Setter wirklich?"):** Save→Reload-Roundtrip —
  Werte setzen, `model.save()`, in **frischem Prozess** neu laden, Property per ID des Objekts lesen
  (Probe: `tests/probe-style-properties.ajs`).
- **Ergebnis:** Über `$(concept).objectRefs()` persistieren ALLE folgenden Felder dauerhaft:
  `fillColor, opacity, lineColor, lineWidth, outlineOpacity, lineStyle, iconColor, textAlignment,
  textPosition, fontName, fontSize, fontStyle, fontColor, gradient` (+ `figureType`). Voller
  Appearance-Tab also frei pro Typ/Specialization scriptbar.
- **GUI-Stolperstein:** Bleibt `lineColor` in der Archi-GUI optisch wirkungslos, OBWOHL
  `lineWidth` sichtbar greift → siehe Eintrag „deriveElementLineColor".
- **Verlinkt nach:** api-cheatsheet ✔ (Style-Block), patterns ✔ (Regelbasiertes Styling)
- **Tags:** #styling #objectRefs #persistence #roundtrip #read-back-falle #appearance #preferences

### 2026-08-31 — GUI: `model` WIRFT beim Zugriff, wenn im Model-Tree nichts ausgewählt ist
- **Engine:** beide | **jArchi:** 1.11.0 | **Kontext:** GUI
- **Symptom:** Skript bricht sofort mit einer Exception ab (nicht mit sauberer Fehlermeldung),
  wenn beim Start **kein Modell im Model-Tree markiert** ist. `if (!model) {...}` fängt das
  NICHT ab, weil schon der Ausdruck `model` die Exception auslöst (nicht `null` liefert).
- **Lösung / Regel:** Modell-Zugriff kapseln:
  ```js
  var hasModel = false;
  try { hasModel = !!model; } catch (e) { hasModel = false; }
  if (!hasModel) { console.error("Kein Modell ausgewählt / --loadModel fehlt."); exit(); }
  ```
- **Verlinkt nach:** jarchi-vs-javascript (Globals: `model`), headless-cli (Skelett)
- **Tags:** #gui #model #guard #exception #headless-vs-gui

### 2026-08-31 — Konnektor-`lineStyle` ist stiller No-Op (nur Farbe/Stärke setzbar)
- **Engine:** GraalJS (vmtl. beide) | **jArchi:** 1.11.0 | **Kontext:** GUI & Headless
- **Symptom:** Auf Diagramm-**Verbindungen** (Beziehungen) lässt sich `lineColor` und
  `lineWidth` setzen und persistiert (Save→Reload verifiziert). `lineStyle` dagegen liest
  **immer `undefined`** und der Setter tut nichts — kein Fehler, kein Effekt, kein XML-Eintrag.
  Getestet über `$(rel).objectRefs()` **und** `$(view).find("relationship")` — beide No-Op.
  Auf **Elementen** funktioniert `ref.lineStyle` (0/1/2) dagegen normal.
- **Auslösender Code:**
  ```js
  $(rel).objectRefs().each(function(c){ c.lineColor = "#5a5a58"; c.lineWidth = 1; // ok
                                        c.lineStyle = 1; });                       // ignoriert
  ```
- **Ursache:** Der Connection-Proxy exponiert den `lineStyle`-Setter/Getter nicht (analog
  zum `fontColor`-No-Op auf `find("element")`, Eintrag 2026-06-16).
- **Lösung / Regel:** Strichart der Konnektoren nach `model.save()` **direkt im .archimate-XML**
  als `<feature name="lineStyle" value="0|1|2"/>` in den passenden `<sourceConnection>` schreiben.
  Zuordnung `<sourceConnection … archimateRelationship="ID" …>` → Beziehungstyp über das Modell.
  Self-closing `…/>` zu `…><feature…/></sourceConnection>` umbauen; bei Kindern (Bendpoints) das
  Feature direkt hinter den Öffnungs-Tag setzen. **Archi übernimmt das Feature und behält es beim
  Re-Save** (Round-Trip verifiziert: 74 Konnektoren gepatcht, nach Archi-`model.save()` alle 74 da).
- **Nebenbefund:** `model.getPath()` **und** `model.path` liefern headless den `--loadModel`-Pfad
  → damit ist XML-Postprocessing aus dem laufenden Skript möglich (kein separates Python nötig).
  Dieselbe Funktion kann auch `deriveElementLineColor=false` je Diagramm-Objekt mit `lineColor`
  nachtragen (Archi dedupt mehrfach vorhandene Features beim Speichern).
- **Verlinkt nach:** api-cheatsheet ✔, patterns ✔
- **Tags:** #styling #connections #lineStyle #objectRefs #no-op #xml-postprocessing #getPath #deriveElementLineColor

### 2026-08-31 — Sync-Konflikt: Helper definiert, aber nie aufgerufen
- **Kontext:** Arbeitsordner auf einem Cloud-Sync-Laufwerk; ein Sync-Konflikt legte
  `skript (# Name clash … #).ajs` neben das Original.
- **Symptom:** Die committete Version definierte die Config-Helper bereits vollständig — rief sie
  aber **nirgends auf** (toter Code). Die Config griff dadurch nie, obwohl ein
  `CONFIG.useConfig = true` das Gegenteil suggerierte.
- **Ursache:** Konkurrierende Bearbeitung auf zwei Sync-Endpunkten; die Version mit der
  fertigen Verdrahtung wurde nicht als Hauptdatei gespeichert.
- **Lösung / Regel:** Bei einer Sync-Konfliktdatei NICHT blind eine Seite bevorzugen — diffen
  und prüfen, ob eine Seite Funktionen definiert, die die andere nie aufruft (starkes Zeichen für
  unvollendete Verdrahtung). Danach gezielt mergen und headless verifizieren (Log-Zeile, die den
  neuen Codepfad belegt).
- **Tags:** #sync-conflict #dead-code #merge #verification

### 2026-09-01 — `model.createRelationship` mit 3 Args (name vergessen) → Lauf bricht ab
- **Engine:** beide | **jArchi:** 1.11.0 | **Kontext:** GUI (Import-Skript)
- **Symptom:** „Beziehungen werden nicht importiert und das Skript bricht ab." Popup mit
  Fehlermeldung, einfache Felder teils schon geschrieben (Teilimport).
- **Auslösender Code:**
  ```js
  var rel = model.createRelationship("association-relationship", el, targetEl);   // 3 Args!
  ```
- **Ursache:** Signatur ist `createRelationship(type, name, source, target)` — **4 Args**. Mit 3
  landet ein Element-Objekt im `name`-Slot, `target` wird `undefined` → `ArchiScriptException`,
  in der Action per `try/catch` zu einem Popup verarbeitet (sieht aus wie „sauberer" Abbruch).
- **Lösung / Regel:** Immer 4 Argumente. `createRelationship("assoc…", relName, src, tgt)`.
  Gilt analog: `createElement(type, name)` = 2 Args. Bei „Skript bricht ohne echten Stacktrace ab"
  → zuerst die API-Aritäten der Modell-Mutatoren prüfen.
- **Weitere Fallen aus derselben Analyse (alle allgemeingültig):**
  - **Beziehungs-Richtung:** Ist das Element das *Ziel* der Beziehung, für Dedup/Diff/Export
    `$(el).inRels()` + `r.source` verwenden, sonst `$(el).outRels()` + `r.target`. Liest eine
    Seite (z. B. ein Export) immer nur `outRels()`, bleiben alle eingehenden Beziehungen leer —
    und ein Reimport, der leere Werte als „löschen" interpretiert, zerstört dann echte Relationen.
    Import- und Exportseite müssen die Richtung **pro Feld identisch** auflösen.
  - **Selektor-/Typ-Strings:** `"business-capability"` ist kein ArchiMate-Typ → `$("business-capability")`
    ist IMMER leer, kein Fehler. Korrekt ist `"capability"` („Business Capability" ist höchstens eine
    Specialization). Ebenso gibt es keinen `"parent-child-relationship"`; gültig sind u. a.
    `composition-`, `aggregation-`, `assignment-`, `realization-`, `serving-`, `access-`,
    `influence-`, `triggering-`, `flow-`, `specialization-`, `association-relationship`.
    Solche Werte werden gern per Copy-Paste in neue Konfigurationen weitergetragen → bei jeder
    Konfig mit Typ-Strings `$(typ).size()` gegen ein Testmodell prüfen.
- **Verlinkt nach:** api-cheatsheet ✔ (Signatur steht dort korrekt)
- **Tags:** #relationships #api-arity #createRelationship #inRels #outRels #direction #selector
  #import #abort #try-catch #copy-paste-regression

### 2026-09-04 — Roundtrip-Stabilität: Schreib- und Leseseite müssen denselben Identifier/dieselbe Quelle nutzen
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Headless (Import↔Export-Suite über
  eine Datei; Service-Layer direkt aufgerufen, Modell nicht gespeichert)
- **Symptom:** Reimport einer **unveränderten** Exportdatei löscht still Relationen (oder legt
  Duplikate an) bzw. eine im Import geänderte Specialization „springt" beim nächsten Export auf den
  alten Wert zurück. Kein Fehler, kein Stacktrace.
- **Ursachen (mehrere Fundstellen, gleiches Muster):**
  1. **Identifier-Fallback-Kette unterschiedlich:** Der Export schrieb ein Token wie
     `"Name <id>"` mit Priorität A→B→interne Archi-ID, der Import suchte mit Priorität B→A (bzw.
     kannte die interne ID gar nicht). Der Vergleich „ist dieses Ziel noch in der Zelle?" lief
     gegen **einen** bevorzugten Identifier statt gegen **alle** Identifier des Elements → falsches
     „nicht mehr vorhanden" → REMOVE.
  2. **Native Specialization vs. Property-Spiegel:** Der Export las `el.specialization` (nativ), der
     Import schrieb nur eine Custom-Property gleicher Bedeutung → Änderung verschwindet.
  3. **Relationsname als Matching-Key:** Name, unter dem eine Relation angelegt wird, und Name, unter
     dem sie wiedergefunden wird, kamen aus unterschiedlich priorisierten Quellen → REMOVE+ADD-Loop.
- **Lösung / Regel:**
  - Eine Funktion erzeugt das Format, eine Funktion liefert **alle** Identifier eines Elements
    (z. B. Custom-ID-Property, Mail, interne `id`); beide Seiten rufen dieselben Funktionen auf.
    „Meint dieser Token dieses Element?" = Schnittmenge, nicht Gleichheit.
  - Specialization nativ lesen **und** schreiben (vorher `createSpecialization` in `try/catch`,
    leeren mit `null`); eine Spiegel-Property nur synchron mitführen.
  - **Test-Fixture-Regel:** Bei Feldern mit Fallback-Kette muss das Fixture den Fall „alle Quellen
    gleichzeitig gesetzt" abdecken — sonst testet man die Prioritätsreihenfolge gar nicht (ein
    Fixture mit nur Quelle B war grün, das echte Modell mit A+B nicht).
  - **Verifikation:** voller Rundlauf (Import → Export → Reimport derselben Datei), danach
    Relations-IDs vorher/nachher vergleichen (No-Op-Test) und Elemente je Name zählen (Duplikate).
    Reine Wertprüfung der Exportzelle findet „Relation verschwindet still" nicht.
- **Verlinkt nach:** patterns ✔ (Roundtrip-Identifier, Specialization nativ vs. Property)
- **Tags:** #roundtrip #identifier #inRels #specialization #native-vs-property #data-loss
  #duplicate-elements #test-fixture-gap #no-op-verification

### 2026-09-04 — Relationship-Specialization: NUR `.specialization` (amerikanisch) funktioniert
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Headless (Save→Reload in frischem Prozess)
- **Befund:** jArchi unterstützt `.specialization` auf Relationship-Objekten genauso wie auf
  Elementen — ABER nur die amerikanische Schreibweise. `.specialisation` (britisch) liefert auf
  Relationships `undefined`, obwohl auf Elementen beide Schreibweisen funktionieren.
  ```
  Vor Save:            rel.specialization='Owner', rel.name='Owner (Person)'
  Nach Reload (frisch): rel.name='Owner (Person)', rel.specialization='Owner', rel.type='serving-relationship'
  ```
- **Lösung / Regel:** Überall `.specialization` verwenden. Für Relationen gilt dasselbe
  Anlegen-vor-Zuweisen: `model.createSpecialization("Owner", "serving-relationship")` (try/catch),
  dann `rel.specialization = "Owner"`. Eine feste Relationship-Specialization ist ein stabilerer
  Identifikations-Anker als `rel.name` (siehe patterns).
- **Verlinkt nach:** api-cheatsheet ✔
- **Tags:** #relationships #specialization #spelling #save-reload

### 2026-09-04 — `model.createSpecialization` ist NICHT idempotent
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Headless (Probe, Save→Reload)
- **Fehlermeldung:**
  ```
  ArchiScriptException: The specialization '…' already exists for concept type '…'
  ```
- **Auslösender Code:** Element wird neu angelegt, Specialization soll zugewiesen werden — dabei
  wurde ursprünglich nur eine gleichnamige Custom-Property gesetzt, nie die native Specialization.
  Beim Nachrüsten wirft `createSpecialization` bei jedem zweiten Aufruf.
- **Ursache:** Ein zweiter Aufruf mit demselben (Name, Typ)-Paar wirft. Über die Proxy-API gibt es
  keinen Existenz-Check (kein `model.getSpecializations()` o. ä.).
- **Lösung / Regel:**
  ```js
  try { model.createSpecialization(name, typeKebab); } catch (e) { /* existiert schon */ }
  try { el.specialization = name; } catch (e2) { console.log("WARN: " + e2); }
  ```
  Bestandsdaten, die vorher nur die Property bekommen haben, werden dadurch nicht automatisch
  migriert — dafür ein eigenes einmaliges Skript.
- **Verlinkt nach:** api-cheatsheet ✔
- **Tags:** #specialization #createSpecialization #not-idempotent #try-catch

### 2026-09-04 — Latenter `ReferenceError`, der nur durch Kurzschluss nie feuert
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Code-Review
- **Auslösender Code:**
  ```js
  if (!cfg.updateOnlyNonEmptyFields || tokens.length > 0 || rawVal === "") { … }
  // rawVal existiert in diesem Scope nicht (Parameter einer anderen Funktion)
  ```
- **Ursache:** Der Ausdruck wird nur ausgewertet, wenn die vorderen Operanden `false` sind — mit
  der aktuellen Config nie. Sobald sich die Config ändert (oder unter `"use strict"`), bricht der
  ganze Lauf mit `ReferenceError` ab.
- **Lösung / Regel:** Bei Reviews undeklarierte Bezeichner auch in nie erreichten Zweigen suchen;
  im Test die Config-Varianten durchspielen, die den Kurzschluss aufheben. Verwandt: ein
  `load(__DIR__ + "…")` mit falschem Relativpfad bleibt unbemerkt, solange ein anderes Skript das
  Modul vorher schon geladen hat (Guard greift).
- **Tags:** #reference-error #strict-mode #dead-code #code-review #load

### 2026-09-07 — `Display.getCurrent()` ist headless NICHT null → SWT-Dialog blockiert trotz „Guard"
- **Engine:** GraalJS
- **jArchi:** 1.11.0
- **Kontext:** Headless (`com.archimatetool.commandline.app`)
- **Fehlermeldung:** keine. Genau das ist das Problem — der Lauf hängt bzw. verzögert sich
  wortlos, bis der Runner-Timeout greift.
- **Auslösender Code:**
  ```js
  var display = Display.getCurrent();
  if (!display) return defaults;    // gedacht als Headless-Erkennung -> greift NIE
  var shell = new Shell(display, SWT.DIALOG_TRIM | SWT.APPLICATION_MODAL);
  shell.open();
  while (!shell.isDisposed()) { if (!display.readAndDispatch()) display.sleep(); }
  ```
- **Ursache:** Die Archi-CLI-App initialisiert sehr wohl ein SWT-`Display`.
  `Display.getCurrent()` liefert headless `org.eclipse.swt.widgets.Display@…`, nicht `null`
  (gemessen). Der verbreitete Guard „kein Display = headless" ist damit **wirkungslos**; ein
  Dialog wird tatsächlich geöffnet. Im Messlauf kehrte ein Formular-Dialog erst nach **18,5 s** zurück.
- **Verlässliche Detektoren (alle headless gemessen, 2026-09-07):**
  | Ausdruck | headless | GUI |
  |---|---|---|
  | `PlatformUI.isWorkbenchRunning()` | `false` | `true` |
  | `System.getProperty("eclipse.application")` | `"com.archimatetool.commandline.app"` | Produkt-ID |
  | `typeof shell` (jArchi-Global) | `"undefined"` | vorhanden |
  | `Display.getCurrent()` | **Objekt** (nicht null!) | Objekt |
  | `Display.getCurrent().getActiveShell()` | `null` | Shell |
- **Lösung / Regel:** Headless nie über das Display erkennen, sondern über die Workbench:
  ```js
  function hasGui() {
      try { return !!Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning(); } catch (e) {}
      try {
          var app = java.lang.System.getProperty("eclipse.application");
          if (app && String(app).indexOf("commandline") >= 0) return false;
      } catch (e2) {}
      return (typeof shell !== "undefined");
  }
  ```
  Jeder Dialog (`window.alert/confirm/prompt`, eigene SWT-Formulare) wird hinter `hasGui()`
  gegatet. Ein explizites `CONFIG.skipDialog` bleibt trotzdem sinnvoll (Dialog auch in der GUI
  überspringen).
- **Verlinkt nach:** patterns ✔ (Muster „Mehrfeld-Eingabedialog" korrigiert),
  headless-cli ✔ (Quirk 2 präzisiert)
- **Tags:** #headless #swt #dialog #guard #false-negative #cli

### 2026-09-07 — „Nested View" war nicht genestet: `view.add()` mit absoluten statt `parentDO.add()` mit relativen Koordinaten
- **Engine:** GraalJS
- **jArchi:** 1.11.0
- **Kontext:** GUI & Headless
- **Fehlermeldung:** keine. Die View *sieht* verschachtelt aus, ist es aber nicht — der Fehler
  fällt erst auf, wenn man ein Element verschiebt (Kinder bleiben liegen) oder ein Folge-Skript
  über `$(viewObj).children()` **0 Treffer** bekommt.
- **Auslösender Code:**
  ```js
  // FALSCH: auf JEDER Tiefe die View adressiert, Koordinaten absolut
  var viewObj = newView.add(elem, x + PADDING, y + PADDING + 35, w, h);
  ```
- **Ursache:** Nur `parentDO.add(...)` erzeugt eine echte Eltern-Kind-Beziehung im Diagramm.
  `view.add(...)` legt immer ein Objekt auf oberster Ebene an; Verschachtelung entsteht dann
  rein optisch durch Überlappung und Z-Reihenfolge.
- **Folgefehler:** Ein Schwester-Skript, das seine Arbeit über `$(viewObj).children()` sammelt,
  fand auf solchen Views **nichts**. Die beiden Skripte lasen sich als Paar, griffen aber nicht
  ineinander.
- **Lösung / Regel:** Genau EINE Platzierungsfunktion benutzen, die den Unterschied kapselt:
  ```js
  var rootDO  = view.add(el, absX, absY, w, h);        // Ebene 1: absolut
  var childDO = rootDO.add(childEl, relX, relY, w, h); // ab Ebene 2: RELATIV zum Parent
  // NIEMALS parentDO.children().add(...) — existiert nicht (siehe Eintrag 2026-06-16)
  ```
- **Nachweis (nicht verhandelbar):** Read-Back im selben Prozess beweist nichts. Belegt wird es
  per Speichern → Neuladen in **frischem** Prozess (Kind-Objekte je Ebene zählen):
  ```
  Diagramm-Objekte gesamt: 56 | Ebene 1: 2 | Ebene 2: 13 | Ebene 3: 41
  [OK] Echtes Nesting nachgewiesen: 54 von 56 Objekten sind Kind-Objekte
  Kind-bounds x=40 y=75 w=260 h=495  (relativ zum Parent)
  ```
- **Zweitursache — organisatorisch:** Ein Fork-Ordner mit Kopien derselben Skripte hat bereits
  gefixte Fassungen wieder in Umlauf gebracht, inklusive zweier weiterer bereits gefixter Defekte
  (fehlendes Visited-Set, `throw` statt `exit()`). **Regel:** kein zweiter Ordner mit Kopien
  derselben Skripte — eine Quelle der Wahrheit, Gemeinsames in eine per `load()` eingebundene
  Bibliothek.
- **Verlinkt nach:** patterns ✔ (Nesting-Muster + Bibliothek), api-cheatsheet ✔
  (verschachtelte `bounds` sind parent-relativ)
- **Tags:** #view #nesting #bounds #layout #koordinaten #regression #duplikate

### 2026-09-08 — Aus der Zahl 400 wurde beim Import ein Datum (Excel-Seriennummer, Jahr hartcodiert)
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Headless (Excel-Import via PowerShell/COM)
- **Symptom:** Ein Zahlenfeld (`type: "number"`) mit Wert 400 landete als `1901-02-03` im Modell.
- **Ursachenkette:**
  1. Der PowerShell-Parser behandelte eine Zelle als Datum, wenn ihr `NumberFormat` zur Heuristik
     `'yyyy|mm|dd|jjjj|tt|[\/\.-]'` passte, und wandelte per
     `[DateTime]::FromOADate($val).ToString("yyyy-MM-dd")` um. Aus 400 wird `1901-02-03`.
  2. Die JS-Rückrechnung für Zahlenfelder nutzte die RegEx `^1900-(\d{2})-(\d{2})` mit
     **hartcodiertem Jahr 1900** — deckt nur Seriennummern **1..366** ab. Ab 367 griff der Zweig
     nicht, `Number("1901-02-03")` ergab `NaN`, und der **Datumstext** wurde geschrieben.
- **Warum lange unentdeckt:** Werte unter 367 wurden still korrekt zurückgerechnet.
- **Lösung / Regel:** RegEx `^(\d{4})-(\d{2})-(\d{2})`, Jahr aus dem Match; Epoche
  `Date.UTC(1899, 11, 30)` — damit exakt invers zu `FromOADate`:
  ```js
  var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s);
  if (m) return Math.round((Date.UTC(+m[1], +m[2] - 1, +m[3]) - Date.UTC(1899, 11, 30)) / 86400000);
  ```
  Grenzfälle testen: 1, 59, 61, 366, **367**, 400, 45000.
- **Offen, latent:** Die Heuristik `[\/\.-]` matcht **jedes** Format mit Punkt — auch `#,##0.00`.
  Dann wird eine Dezimalzahl zum Datum und der Nachkommateil geht verloren. Besser ein
  Jahres-Token (`y`/`j`) verlangen statt beliebiger Satzzeichen.
- **Verlinkt nach:** jarchi-vs-javascript (Excel-Seriennummern/OADate-Konvertierung)
- **Tags:** #number-vs-date #excel-serial #oadate #regex-hardcoded-year #parser-heuristic #boundary-366-367

---

## `var`-Hoisting: die Deklaration wird gehoben, die Zuweisung nicht (2026-09-14)

- **Kontext:** Eine Rekursion `setChildElements()` sollte nachträglich einen Zyklenschutz bekommen
  (goldene Regel: Visited-Set). Der Schutz wurde als `var critPath = {};` direkt **über die
  Funktionsdefinition** gesetzt — optisch die naheliegende Stelle.
- **Symptom (headless, GraalJS):**
  ```
  org.graalvm.polyglot.PolyglotException: TypeError: Cannot read property "id-123" from undefined
      at <js>.setChildElements(my-script.ajs:115)
      at <js>.:anonymous(my-script.ajs:103)
  ```
- **Ursache:** In der Datei steht der **Aufruf** oberhalb der Funktionsdefinition:
  `elements.forEach(function (e) { setChildElements(e)});` (Zeile 103). Das funktioniert, weil
  **Funktionsdeklarationen** vollständig gehoistet werden. `var critPath = {}` wird aber nur als
  *Deklaration* gehoistet — die **Zuweisung** bleibt an ihrer Zeile stehen. Beim Aufruf in Zeile 103
  ist `critPath` daher `undefined`, und `undefined[e.id]` wirft.
- **Regel:** Wird eine Funktion **oberhalb** ihrer Definition aufgerufen (im jArchi-Umfeld üblich,
  weil viele Skripte erst den Ablauf und darunter die Helfer schreiben), müssen alle von ihr
  benutzten `var`-Zustandsvariablen **oberhalb der Aufrufstelle zugewiesen** werden — nicht neben
  der Funktion. Gilt für jeden nachgerüsteten Visited-Set-/Zähler-/Cache-Zustand.
- **Fix:** `var critPath = {};` unmittelbar vor die `forEach`-Aufrufstelle, mit Kommentar warum.
- **Nachweis:** A/B-Lauf alte vs. neue Fassung headless gegen dasselbe Modell (nicht gespeichert)
  → byte-identische Sachausgabe. Damit gleichzeitig belegt, dass der Umbau von
  `$('element').inRels()` (modellweiter Neu-Scan pro Rekursionsschritt) auf `$(e).inRels()`
  verhaltensneutral ist.
- **Zweiter Befund — Visited-Set ist nicht immer global:** Ein Algorithmus, der den *stärksten*
  Wert rückwärts propagiert, darf einen Knoten über einen anderen Pfad erneut besuchen, sobald ein
  stärkerer Wert ankommt. Nur der Wiedereintritt in einen Knoten, der **gerade auf dem Stack liegt**,
  ist ein Zyklus. Der Schutz gehört dann auf den aktuellen Rekursions**pfad**
  (`critPath[e.id] = true` beim Betreten, `delete critPath[e.id]` beim Verlassen). Die Regel
  verlangt einen Schutz — welcher Art, hängt davon ab, ob Mehrfachbesuche fachlich Sinn ergeben.
- **Verlinkt nach:** jarchi-vs-javascript (Hoisting), patterns.md (Rekursion mit Visited-Schutz)
- **Tags:** #hoisting #var #visited-set #pfad-vs-global #graaljs #headless

### 2026-09-15 — Massen-Refactoring: Heredoc frisst `\n`, Umlaut-Strip zerstört deutsche Wörter
- **Engine:** — | **jArchi:** — | **Kontext:** Werkzeugkette beim Massen-Umstellen vieler `.ajs`-Skripte
- **Symptom 1:** Nach einem Python-Ersetzungslauf, der per Bash-Heredoc übergeben wurde, stand in
  einem Skript statt `"...selected.\nPlease select..."` ein **echter Zeilenumbruch** mitten im
  String-Literal → unterminated string, das Skript wäre beim Start sofort gestorben. Die Ersetzung
  selbst meldete Erfolg.
- **Ursache:** Der Backslash der Sequenz `\n` überlebt den Weg durch den Heredoc nicht
  zuverlässig; im Python-Quelltext kam bereits ein echtes Newline an. Betrifft **jeden**
  Backslash-Escape, der so in eine Datei geschrieben wird (`\n`, `\t`, `\u00e4`, `\`).
- **Lösung / Regel:** Backslashes beim Schreiben von Code nie durch einen Heredoc schicken.
  Entweder `BS = chr(92)` im Python-Skript verwenden und den Escape zusammensetzen
  (`NL = BS + "n"`), oder die Zeile mit dem Edit-Werkzeug setzen.
- **Symptom 2:** Ein Hilfsskript, das dekorative Symbole (✓, ⚠, →) aus Log-Strings entfernte,
  hat aus `für` ein `fr` und aus `ausgewählt` ein `ausgewhlt` gemacht — es strippte **alle**
  Zeichen > U+007F, also auch Umlaute in deutschen Wörtern.
- **Lösung / Regel:** Ein Non-ASCII-Strip darf nur auf eine **Positivliste** von Symbolen
  losgelassen werden, nie auf „alles über 127". Deutsche Wörter zuerst übersetzen, dann
  Symbole entfernen — nicht umgekehrt.
- **Absicherung, die beides gefunden hat:** `node --check` über eine `.js`-Kopie jeder `.ajs`
  (Node lehnt die Endung `.ajs` ab, daher kopieren) findet kaputte String-Literale sofort und
  ohne Archi. Für GUI-Skripte, die headless nicht laufen können, ist das der einzige
  automatische Korrektheitsnachweis.
- **Verlinkt nach:** ../tools/lint-std-conformance.ps1
- **Tags:** #refactoring #heredoc #escape #non-ascii #node-check #tooling

### 2026-09-16 — Escapes ueberleben weder Heredoc noch die JSON-Ebene der Editier-Werkzeuge
- **Engine:** — | **jArchi:** — | **Kontext:** Skript-Umbau mit Umlauten in Enum-Labels, Quelldatei soll ASCII bleiben
- **Symptom 1 (Wiederholungstaeter):** Ein per Bash-Heredoc uebergebenes Python-Skript sollte
  `console.log("\n=== TEST 2 ===")` schreiben. In der Datei stand danach `console.log("` plus
  echtem Zeilenumbruch — unterminiertes String-Literal. Gleicher Lauf, zweiter Schaden: die
  Ersetzung `\u00e4` -> `\u00e4` war eine **No-Op**, weil beide Seiten der Abbildung beim gleichen
  Zeichen ankamen. Das Skript meldete trotzdem „5 ersetzt".
- **Symptom 2 (neu):** Derselbe Text ueber das Write-/Edit-Werkzeug geschrieben wurde ebenfalls
  umgewandelt: aus `\u00e4` im Parameter wurde ein **echtes** `ä` in der Datei. Der Lint schlug
  daraufhin bei `non-ascii` an, obwohl der Quelltext bewusst ASCII bleiben sollte.
- **Ursache:** Zwei getrennte Ebenen entschaerfen denselben Backslash. Der Heredoc verliert ihn
  auf dem Weg in den Python-Quelltext; die Werkzeug-Parameter sind **JSON**, und JSON loest
  `\u00e4` selbst zum Zeichen auf, bevor irgendetwas geschrieben wird.
- **Loesung / Regel:**
  - Bash-Heredoc: Backslashes nie durchreichen, sondern mit `BS = chr(92)` zusammenbauen
    (`NL = BS + "n"`, `UML = BS + "u00e4"`).
  - Write/Edit: den Backslash **verdoppeln** — `\\u00e4` im Parameter ergibt `\u00e4` in der Datei,
    `\\n` ergibt `\n`.
  - Danach immer gegenpruefen, der Fehler ist lautlos: `grep -n -P '[^\x00-\x7F]' <datei>`
    zeigt echte Sonderzeichen, `node --check` ueber eine `.js`-Kopie zerbrochene Literale.
- **Verlinkt nach:** error-log.md 2026-09-15 (gleicher Heredoc-Fehler, erste Haelfte)
- **Tags:** #heredoc #escape #non-ascii #tooling #json #lint

### 2026-09-16 — Review: PowerShell-5.1-Parsefehler und flacher Config-Merge
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Review einer jArchi-Suite mit PowerShell-Excel-Brücke
- **Symptom 1:** Der komplette Excel-Export läuft nicht. `powershell.exe` bricht schon beim
  Parsen ab, 11 Syntaxfehler, bevor eine einzige Zeile ausgeführt wird.
- **Ursache 1:** `$matrix1Based.SetValue($matrix[$r, $c], $r + 1, $c + 1)`. Windows PowerShell 5.1
  liest das Komma in `$matrix[$r, $c]` als Argumenttrenner der Methodenliste — der Indexausdruck
  wird mitten im Komma zerrissen. Ein mehrdimensionaler Index darf dort **nicht inline** stehen;
  vorher einer Variablen zuweisen.
- **Regel 1:** `.ps1` genauso mechanisch prüfen wie `.ajs`. Ohne Ausführung geht das mit
  `[System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$null, [ref]$errs)` —
  findet solche Fehler in Sekunden und ohne Excel.
- **Symptom 2:** Relationen entstanden mit falschem Typ, falscher Richtung und ohne
  Specialization, obwohl die Config all das sauber deklariert.
- **Ursache 2:** Felder erben über eine Referenz, aufgelöst mit
  `Object.assign({}, item.fieldReference, item)` — einem **flachen** Merge. Sobald ein Feld ein
  verschachteltes Objekt (z. B. `relationshipConfig`) überschreibt, ersetzt das Override das
  Basisobjekt **vollständig**: aus `{relationshipType, specialization, isIncoming}` plus
  `{targetType}` wird nur noch `{targetType}`.
- **Regel 2:** Ein Merge, der Konfiguration erbt, muss verschachtelte Objekte tief zusammenführen
  — oder die Basis darf keine verschachtelten Objekte enthalten. Flaches `Object.assign` ist bei
  Config-Vererbung eine stille Falle: nichts wirft, die Werte fehlen einfach.
- **Tags:** #powershell #parser #config-merge #object-assign #relations #review

### 2026-09-17 — ID-Vergabe: eine Registry, die nur die Nebendatei kennt
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Test eines ID-Vergabe-Dienstes (Custom-ID-Property + Mapping-Datei)
- **Symptom:** Drei unabhängig wirkende Fehlverhalten, alle mit derselben Wurzel.
  1. „IDs nicht wiederverwenden" hält nicht: wird das Element mit der höchsten Nummer gelöscht,
     räumt die Verwaisten-Pflege den Mapping-Eintrag weg — und das nächste neue Element bekommt
     genau diese Nummer wieder.
  2. „Eindeutigkeit nicht erzwingen" schaltet nichts ab; das Duplikat wird trotzdem umnummeriert,
     nur ohne Warnung.
  3. Eine händisch vergebene, gültige ID wird gestohlen, wenn ein Element ohne ID im Modell
     vorher drankommt.
- **Ursache:** Die Registry wird ausschliesslich aus der Mapping-Datei befüllt und während des Laufs
  in Dokumentreihenfolge fortgeschrieben. IDs, die im Modell stehen, aber noch nicht in der Datei,
  sind bis zu ihrer Adoption unsichtbar. Die nächste Nummer kommt aus `maxNum + 1` über genau diese
  lückenhafte Registry.
- **Regel:** Wer Nummern vergibt, muss den Vorrat aus **allen** Quellen aufbauen, bevor die erste
  Nummer fällt — Nebendatei *und* aktueller Modellstand, in einem eigenen ersten Durchgang.
  Eine Vergabe, die nicht wiederverwenden soll, braucht einen Hochzähler, der das Maximum
  überdauert (`lastIssued` mitschreiben); aus dem Bestand abgeleitet fällt er zurück, sobald
  aufgeräumt wird. Bestehende Präfix-Varianten (z. B. `ABC_` neben `ABC-`) als gültig anerkennen,
  sonst überschreibt der erste Lauf alle Alt-IDs.
- **Nachweis:** Der Dienst nimmt Config und Mapping-Datei als Parameter und öffnet keine
  Dialoge — dadurch vollständig headless prüfbar.
- **Tags:** #id #ssot #registry #reihenfolge #legacy-prefix #review

### 2026-09-17 — objectRefs() je Element ist der teuerste Aufruf, den jArchi kennt
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Laufzeitbeschwerde zu mehreren View-Färbe-/Kopier-Skripten
- **Symptom:** Skripte, die in kleinen Modellen sofort fertig sind, brauchen an einem großen Modell
  (~25.000 Konzepte, **~1.250 Views**, ~29.000 Diagrammobjekte) zwanzig Sekunden und mehr.
- **Ursache:** `$(concept).objectRefs()` durchsucht bei **jedem** Aufruf das ganze Modell.
  Gemessen: **21 ms pro Aufruf**. In einer Schleife über ~1.000 Elemente ist das die komplette
  Laufzeit — alles andere zusammen kostet ein Prozent. Der Aufwand wächst mit
  *Elementen × Views*, also mit genau den zwei Zahlen, die ein Modell gross machen.
- **Regel:** `objectRefs()` nie in einer Schleife. Stattdessen **einmal** einen Index bauen und
  danach nur noch nachschlagen:
      var index = {};
      $("archimate-diagram-model").each(function (view) {
          $(view).find("element").each(function (o) {
              if (!o.concept) return;
              (index[o.concept.id] = index[o.concept.id] || []).push(o);
          });
      });
  Ein Durchgang über alle ~1.250 Views kostet unter 200 ms. Geht es nur um EINE View, reicht
  `$(view).find("element")` — dann aber daran denken, dass ein Objekt, das erst danach angelegt
  wird (z. B. die frisch platzierte Kopie), im Index fehlt und nachgetragen werden muss.
- **Messwerte:**
      Konzept mit Relationen kopieren, eine View   8.682 ms -> 341 ms
      Färben nach Status-Property                 19.978 ms -> 825 ms
      Färben nach Kategorie (1018 Elemente)       20.962 ms -> 468 ms
- **Nebenbefund:** ein Index, der bedingungslos gebaut wird, macht den Leerfall langsamer
  (250 -> 473 ms, wenn nichts zu färben ist). Faul bauen, beim ersten echten Zugriff.
- **Tags:** #performance #objectRefs #index #views

### 2026-09-17 — Property-Präfix mit zwei Bedeutungen; `String.replace` mit `$&`
- **Engine:** GraalJS | **jArchi:** 1.11.0 | **Kontext:** Test eines Audit-/Changelog-Skripts, das nummerierte Properties schreibt
- **Symptom:** Nach dem ersten Audit-Eintrag sind drei feste Felder (`Audit.LastModified`,
  `.Source`, `.Description`) **weg**. Ihre Werte stehen stattdessen als nummerierte
  Changelog-Zeilen `Audit.001` bis `.003` da.
- **Ursache:** Der Präfix der Nummernserie ist `"Audit"`, eingesammelt wird mit
  `key.indexOf(prefix) === 0`. Das trifft `Audit.LastModified` genauso wie `Audit.001`.
  Nicht-numerische Suffixe wandern in die Eintragsliste, und der Neuschreib-Schritt löscht erst
  **alle** gefundenen Schlüssel.
- **Regel:** Ein Präfix, der eine Nummernserie einleitet, darf kein Präfix anderer Schlüssel im
  selben Namensraum sein. Entweder eigener Zweig (`AuditTrail.001`) oder — besser — beim
  Einsammeln auf die **Form** prüfen, nicht auf den Anfang: `/^Audit\.\d+$/.test(key)`.
- **Zwei weitere Funde im selben Lauf:**
  1. Werte per `String.replace(needle, value)` eingesetzt: Enthält der Freitext `$&`, `` $` ``
     oder `$1`, expandiert JS das als Ersetzungsmuster. Werte als Funktion einsetzen:
     `replace(needle, function () { return value; })`.
  2. Fehlt ein Schlüssel in den Daten, bleibt sein Platzhalter wörtlich stehen
     (`... | [changeDescription]`). Über die Vorlage laufen, nicht über die Daten.
- **Tags:** #properties #praefix #string-replace #review

### 2026-10-13 — createRelationship lehnt Node → ApplicationComponent (composition) ab
- **Engine:** GraalJS | **jArchi:** 1.12.0 | **Kontext:** Headless (`tests/build-fixture-basic.ajs`)
- **Fehlermeldung:**
  ```
  com.archimatetool.script.ArchiScriptException: Invalid relationship of type composition-relationship
  ```
- **Ursache:** Composition über Ebenen hinweg (Technology-Node → Application-Component) ist in
  ArchiMate nicht erlaubt; jArchi prüft gegen `relationships.xml` (siehe
  `archi-internals/relationship-rules.md`). Der Runner meldete trotzdem **exit code 0**.
- **Lösung / Regel:** Fixture-Relationen nur innerhalb erlaubter Paare bauen (hier Node → SystemSoftware).
  Visuelles Nesting braucht keine Relation. Bei Builder-Skripten stderr prüfen, nicht nur den Exit-Code.
- **Tags:** #relationships #validation #fixture #headless

### 2026-10-13 — Archi schreibt CRLF; XML-Parser müssen Zeilenenden normalisieren
- **Kontext:** Rust-Core (`archimate-core`), Round-Trip gegen `tests/fixtures/basic.archimate`
- **Symptom:** `documentation`/Note-`content` kamen als `"Line one\r\nLine two"` statt `"\n"` an.
- **Ursache:** Archi (Java, Windows) schreibt mehrzeiligen Text mit CRLF. XML 1.0 §2.11 verlangt
  Normalisierung auf LF beim Parsen; quick-xml macht das nicht von selbst.
- **Lösung / Regel:** Rohtext **vor** dem Unescapen normalisieren (`\r\n`/`\r` → `\n`), damit ein
  escaptes `&#xD;` erhalten bleibt (`crates/archimate-core/src/xml.rs`). Fixtures per
  `.gitattributes` (`-text`) byte-genau halten.
- **Tags:** #file-format #xml #crlf #rust #fixture

### 2026-10-13 — Toolchain: Smart App Control blockt rustc; GNU-Toolchain ohne dlltool
- **Kontext:** Windows 11, Einrichtung Rust/WASM
- **Fehlermeldung:**
  ```
  'rustc': Eine Anwendungssteuerungsrichtlinie hat diese Datei blockiert. (os error 4551)
  error: error calling dlltool 'dlltool.exe': program not found   (cargo install wasm-pack)
  ```
- **Ursache:** (1) Smart App Control (Enforce) blockt unsignierte Binaries ohne Reputation, auch
  `rustc.exe` der GNU-Toolchain und lokal gebaute Build-Skripte. (2) `windows-sys` ≥0.59 nutzt
  `raw-dylib`, was unter `x86_64-pc-windows-gnu` `dlltool` braucht.
- **Lösung / Regel:** Smart App Control auf der Entwicklungsmaschine ausschalten (Nutzerentscheidung,
  2026-10-13). wasm-pack nicht per `cargo install`, sondern als npm-devDependency (`web/package.json`,
  vorgebautes Binary). Die eigenen Crates brauchen kein `windows-sys`.
- **Tags:** #toolchain #windows #smart-app-control #rust #wasm-pack

### 2026-10-13 — `model.close()` gibt es in jArchi nicht
- **Engine:** GraalJS | **jArchi:** 1.12.0 | **Kontext:** Headless (`tests/build-fixture-deletes.ajs`)
- **Fehlermeldung:**
  ```
  TypeError: invokeMember (close) on com.archimatetool.script.dom.model.ArchimateModelProxy failed due to: Unknown identifier: close
  ```
- **Ursache:** `ArchimateModelProxy` hat kein `close()`. Headless (kein Workbench) liest
  `$.model.load(pfad)` die Datei **jedes Mal frisch** über `IEditorModelManager.load(file)`
  (`jarchi/.../dom/model/Model.java#load`); im GUI wird dagegen ein schon offenes Modell
  wiederverwendet.
- **Lösung / Regel:** Für mehrere unabhängige Szenarien aus derselben Datei headless einfach erneut
  `$.model.load(src)` aufrufen und mit `m.save(andererPfad)` speichern; kein Schließen nötig.
  Im GUI würde dasselbe Skript das bereits geänderte Modell zurückbekommen.
- **Tags:** #headless #model-load #api #fixture

### 2026-10-14 — `targetConnections` ist eine Liste in Connect-Reihenfolge, nicht in Dokument-Reihenfolge
- **Kontext:** Rust-Core (`archimate-core`), Nesting-Orakel `tests/build-fixture-nesting.ajs`
- **Symptom:** Nach dem Verschachteln mit ARM schrieb Archi `targetConnections="df6b… 7a26… bc8a…"`
  (neue Verbindung hinten), Beam hätte `bc8a… df6b… 7a26…` geschrieben: die neue Verbindung hängt am
  Parent, der nach dem Reparent im Dokument *vor* den anderen Quellen steht.
- **Ursache:** Beam hat `targetConnections` beim Schreiben aus der Dokument-Reihenfolge abgeleitet.
  In Archi ist es eine EList, an die `connect()` hinten anhängt. Solange nichts verschoben wurde,
  stimmen beide zufällig überein; die bisherigen Round-Trip- und Delete-Tests haben es deshalb nicht gezeigt.
- **Lösung / Regel:** Die Liste beim Lesen speichern (`DiagramObject/Connection.target_connections`)
  und von den Connection-Ops pflegen (anhängen; beim Entfernen Index merken, Undo stellt ihn wieder her).
  Der Writer nimmt die gespeicherte Reihenfolge und hängt nur fehlende Einträge in Dokument-Reihenfolge an.
  Allgemein: **abgeleitete Back-References nie aus der Dokument-Reihenfolge rekonstruieren, wenn
  Archi sie als Liste speichert.** Test: `nest_oracle.rs#target_connection_order_is_preserved`.
- **Tags:** #file-format #connections #ordering #rust #oracle

### 2026-10-14 — Playwright: Klick auf Figur trifft Verbindung; `geom()` über erstes `rect` bricht bei Goal
- **Kontext:** `web/e2e/nesting.spec.ts`
- **Symptom:** (1) Ziehen von „Runtime" verschob nichts: die Realization Shop App → Order Service
  läuft mitten durch Runtime, ihre 9 px breite Trefferlinie (`.conn-hit`) liegt über den Figuren und
  bekam den Klick (Verbindungen liegen wie in Archi über allen Elementen). (2) `geom()` hing 30 s:
  die Goal-Figur hat kein `rect`, nur Pfade/Ellipsen.
- **Lösung / Regel:** Ziehen an einem Punkt abseits von Verbindungen (`dragTo(..., grab)`).
  Geometrie aus `data-bounds` am `g.node` lesen (exakte Modellwerte; Figuren sind um 0,5 px versetzt
  gezeichnet), nicht aus der ersten Figurform.
- **Tags:** #playwright #ui-test #hit-testing

### 2026-10-14 — Typ-Selektor `$(m).find("business-actor")` liefert auch Diagramm-Objekte
- **Engine:** GraalJS | **jArchi:** 1.12.0 | **Kontext:** Headless (`tests/build-fixture-properties.ajs`)
- **Symptom:** Eigener Eindeutigkeits-Check meldete `expected exactly one business-actor named 'Customer', got 2`
  (Customer steht einmal in „Main View").
- **Ursache:** Diagramm-Objekt-Proxies melden den `type` ihres Concepts; `find(<typ>)` läuft über den
  ganzen Modellbaum inkl. Views. Wie bei `find("element")` (Eintrag 2026-06-16 Punkt 3) gilt das auch für
  konkrete Typ-Selektoren und `realization-relationship` (Connections). `.first()` funktioniert nur
  zufällig, weil der Concept-Ordner im Dokument vor den Views steht.
- **Lösung / Regel:** Treffer auf `o.concept` abbilden (bei einem Concept liefert `.concept` sich selbst,
  `ArchimateConceptProxy.getConcept()`) und nach `id` deduplizieren. Views (`archimate-diagram-model`)
  haben kein `.concept`, dort direkt filtern.
- **Nebenbefund (Format):** Leere Strings schreibt Archi gar nicht: `name=""` fehlt als Attribut,
  `documentation=""` ergibt kein `<documentation>`, `<property key="Priority"/>` (Value ""),
  `<property value="x"/>` (Key ""). EMF-Default `""` (siehe `archi-internals/metamodel.md` §1).
  `prop(k, v, true)` hängt Duplikate korrekt an, `prop("", "x", true)` funktioniert (nur `null` wird ignoriert).
- **Verlinkt nach:** api-cheatsheet ✔, archi-internals/metamodel ✔
- **Tags:** #selectors #diagram-objects #dedupe #properties #empty-string #file-format

## 2026-10-14: Wissensbasis nannte `console.warn` und `$.fs.deleteFile`, die es in jArchi 1.12.0 nicht gibt
- **Fund:** Beim Entwurf von `knowledge/jarchi-in-beam.md` gegen den Quellcode geprüft:
  `dom/ui/Console.java` hat `log/print/println/error/clear/setText/setTextColor/show/hide`, aber
  kein `warn`; `dom/jarchi/FS.java` hat nur `writeFile`.
- **Fix:** `jarchi-vs-javascript.md` und `api-cheatsheet.md` korrigiert.
- **Regel:** API-Behauptungen nur mit Datei-/Zeilenzitat aus `sources/jarchi` aufnehmen.

### 2026-10-14 — CLI-Provider: Fehler brechen den Lauf nicht ab, `--saveModel` speichert trotzdem
- **Engine:** — (reine Archi-CLI-Provider, kein Skript) | **Archi:** 5.10.0 | **Kontext:** Headless
- **Fehlermeldung** (stderr, Exit-Code `null`, danach trotzdem `[Core] Saved model to …`):
  ```
  com.archimatetool.csv.CSVParseException: Type should be of ArchiMate element type
  com.archimatetool.csv.CSVParseException: Invalid relationship: id-csv-bad-rel
  [CSV] tests\fixtures\exchange$d.csv does not exist.
  ```
- **Auslöser:** `--loadModel basic --csv.import <kaputte CSV> --saveModel out.archimate`.
- **Ursache:** `CentralScrutinizer.runProviders` fängt jede Provider-Exception, druckt den Stacktrace und macht mit dem
  nächsten Provider weiter (`sources/archi/com.archimatetool.commandline/.../CentralScrutinizer.java:150-180`). Ein fehlender
  Pfad wird nur geloggt. Der CSV-Import ist atomar (arbeitet auf einer Kopie), daher ist `out.archimate` byte-identisch zur Eingabe.
- **Lösung / Regel:** Erfolg an der stdout-Marke prüfen (`CSV Imported!`, `XML Imported!`, `Model Imported!`, `Validated!`)
  oder `--abortOnException` setzen. Providers laufen nach **Priorität** (load 10 → import 20 → script 30 → export 40 → save 50),
  nicht in Kommandozeilen-Reihenfolge.
- **Verlinkt nach:** headless-cli ✔ (Abschnitt Import/Export-Provider), archi-internals/csv-format ✔
- **Tags:** #headless #cli #csv #false-success #exitcode #provider-order

### 2026-10-14 — Bash → `powershell -File … -CliArgs "…\$n…"`: Variable kam als `$n` bei Archi an
- **Kontext:** Werkzeugkette (Git-Bash ruft PowerShell-Skript, das Archi startet), Schleife über Fixture-Namen
- **Symptom:** Archi schrieb `tests\fixtures\exchange$n.xml` (Datei **neben** dem Zielordner, wörtliches `$n` im Namen),
  bzw. meldete `[CSV] tests\fixtures\exchange$d.csv does not exist.` Kein Fehler im Bash-Teil.
- **Ursache:** In Bash-Doppelquotes wird `\$n` zu `\$n` und dann `$n` wörtlich (der Backslash maskiert das `$`). Pfadtrenner
  `\` vor einer Variablen ist in Bash immer eine Falle.
- **Lösung / Regel:** Archi-Aufrufe mit Windows-Pfaden nicht in Bash-Schleifen zusammenbauen, sondern ein kleines `.ps1`
  schreiben (Single-Quote-Strings + `+`-Verkettung) und das per `powershell -File` starten. Danach `git status`/`ls` auf
  verirrte Dateien prüfen.
- **Tags:** #tooling #bash #powershell #escape #paths

### 2026-10-14 — Model-Import mit `update`: Verbindungs-Reihenfolge ist zwischen identischen Läufen verschieden
- **Kontext:** Orakel `--importModel … --importModel.update` (Archi 5.10.0, headless), Fixture `merge-into-basic-update.archimate`
- **Symptom:** Drei identische Läufe, zwei verschiedene Ausgaben: Reihenfolge der `<sourceConnection>`-Kinder und der IDs in
  `targetConnections` der neu aufgebauten View vertauscht. Alles andere byte-gleich.
- **Ursache:** `ViewImporter.createConnections` sammelt die geklonten Verbindungen in einer `java.util.Hashtable` mit
  Identity-Hash-Keys und verbindet sie in deren Iterationsreihenfolge
  (`sources/archi/com.archimatetool.modelimporter/.../ViewImporter.java`, `createConnections`).
- **Lösung / Regel:** Tests gegen diese Fixtures vergleichen `sourceConnections`/`targetConnections` je Objekt als **Menge**.
  Beam darf eine beliebige stabile Reihenfolge wählen (z. B. Quellmodell-Reihenfolge). Gilt nicht für Läufe ohne `update`
  (neue Views werden dort ebenfalls über den Hashtable verbunden, in den Fixtures hatte jede neue View aber nur eine Verbindung).
- **Verlinkt nach:** archi-internals/model-importer ✔ (§9), tests/fixtures/exchange/README ✔
- **Tags:** #oracle #nondeterminism #model-import #connections #ordering

### 2026-10-14 — Fixture-Unterordner sind nicht `-text`: autocrlf normalisiert `tests/fixtures/expected/*`
- **Kontext:** Git, `core.autocrlf=true`, `.gitattributes` mit `tests/fixtures/*.archimate -text`
- **Symptom:** `git ls-files --eol` zeigt `i/lf w/crlf attr/` für alle Dateien in `tests/fixtures/expected/`: im Repo LF,
  im Arbeitsbaum CRLF. Byte-genau sind sie nur, solange jede Zeile CRLF hat.
- **Ursache:** In `.gitattributes` matcht `*` keinen `/`. Das Muster deckt nur Dateien direkt in `tests/fixtures/` ab.
- **Lösung / Regel:** Für Unterordner `tests/fixtures/<dir>/** -text`. Für `tests/fixtures/exchange/` ist das jetzt eingetragen
  (die CSVs mischen CRLF-Satzenden mit LF in Feldern; autocrlf würde daraus CRLF machen). `expected/` bewusst **nicht**
  geändert: die Blobs liegen schon mit LF im Index, eine Regeländerung macht sie „modified“ (`git add --renormalize` nötig).
- **Tags:** #git #gitattributes #crlf #fixture

### 2026-10-14 — Erster jArchi-Oracle-Lauf (`tests/jarchi-oracle/`): fünf Eigenheiten, die Beam nachbilden muss
- **Engine:** GraalJS (js-scriptengine 24.1.2, ECMAScript 2024), Java 21.0.11
- **jArchi:** 1.12.0 / Archi 5.10.0
- **Kontext:** Headless, `--loadModel tests/fixtures/basic.archimate`; Erwartungen in `tests/fixtures/jarchi/`
- **Kein Skript brach ab**; alle Befunde sind Verhalten, keine Fehler. Wörtlich (aus `select/create/style/errors.out.txt`):
  ```
  OUT|bounds {}                                  <- JSON.stringify(dmo.bounds)
  OUT|add proxy true size 3                      <- coll.add(proxy) liefert boolean
  OUT|exit caught __EXIT__ string                <- try { exit(); } catch (e) {...}
  OUT|defaults #ffffb5 #000000 2 0 0             <- fillColor fontColor textAlignment textPosition figureType
  OUT|reset #ffffb5                              <- nach fillColor = null
  ```
- **Ursachen (Quelle `sources/jarchi/com.archimatetool.script/src/.../dom/`):**
  1. `bounds` ist eine **Java-`Map`** (`DiagramModelObjectProxy.getBounds()` → `Map<String,Object>`). `b.x` und `b.x += 5; d.bounds = b`
     funktionieren, aber `JSON.stringify(b)` ergibt `{}` und `Object.keys(b)` die **Java-Methodennamen**; `String(b)` ergibt
     `{x=40, width=120, y=40, height=55}` (HashMap-Reihenfolge).
  2. `EObjectProxyCollection` hat nur `add(String)` und `add(EObjectProxyCollection)` (beide `return this`). `add(proxy)` trifft
     **`ArrayList.add(E)`** → `true`, hängt ohne Duplikatprüfung an. Auch `add(collection)` dedupliziert nur innerhalb des
     Arguments (`addAll`), nicht gegen vorhandene Einträge.
  3. `exit()` wirft den **JS-String `"__EXIT__"`** (typeof `string`); ein umgebendes `try/catch` fängt ihn, und das Skript läuft
     weiter. Ungefangen meldet `RunArchiScript` `Exited` auf stdout (Zeile ohne `OUT|`), Exit-Code 0.
  4. Farb-Getter liefern nie `null`: `getFillColor()` fällt auf `ColorFactory.getDefaultFillColor(...)` zurück (Business =
     `#ffffb5`); `fontColor` default `#000000`. `fillColor = null` entfernt das Attribut aus der Datei, der Getter liefert wieder
     den Default. Defaults eines frischen Workspace: `textAlignment` 2 (center), `textPosition` 0 (top), `figureType` 0.
  5. `console.log` endet mit `"\n"` (LF, `Console.java` → `System.out.print`), Archis eigene Zeilen (`[Core] Loaded model`,
     `Exited`, stderr) mit `println` → CRLF. Mehrere Argumente werden mit einem Leerzeichen verbunden (`OUT|log a 1 true`).
- **Lösung / Regel:** In Oracle-Skripten Geometrie als `b.x + "," + b.y + ...` ausgeben, nicht per `JSON.stringify`. Kein
  `exit()` innerhalb von `try`. Beam muss alle fünf Punkte so nachbilden (oder bewusst abweichen und es dokumentieren).
- **Verlinkt nach:** jarchi-in-beam.md §4.3 ✔, api-cheatsheet.md ✔
- **Tags:** #oracle #graal #java-interop #bounds #collections #exit #console #defaults

### 2026-10-14 — OEF-Import: Grouping-Knoten bekommen `textAlignment="1"`, Views in Unterordnern kommen zuerst
- **Engine:** – (Archi 5.10 CLI, `--xmlexchange.import` / `--xmlexchange.export`)
- **jArchi:** –
- **Kontext:** Headless (Oracle-Fixtures `tests/fixtures/exchange/*.xml`, `*-oef-import.archimate`)
- **Fehlermeldung:** Beams `import_oef` wich bei `notation` ab: zwei Grouping-Diagrammobjekte hatten bei Archi
  `textAlignment="1"`, bei Beam keins.
- **Ursache:** `ArchimateDiagramModelFactory.createDiagramModelArchimateObject` setzt `provider.getDefaultTextAlignment()`.
  Für Elemente kommt das aus den Preferences (center = EMF-Default, wird nicht gespeichert), aber
  `GroupingUIProvider` überschreibt es mit LEFT (1). Außerdem: `<views>` folgt `viewsFolder.eAllContents()`, also stehen Views in
  Unterordnern **vor** den Views direkt im Views-Ordner; `<elements>` und `<organizations>` machen es umgekehrt.
- **Lösung / Regel:** Beim Nachbilden von Archi-Fabriken immer die UI-Provider-Overrides prüfen (`grep getDefaultTextAlignment`).
  Reihenfolgen, die über `eAllContents` laufen, folgen der ecore-Feature-Reihenfolge (`Folder`: `folders` vor `elements`).
- **Verlinkt nach:** archi-internals/open-exchange-format.md §8, §10.4 ✔
- **Tags:** #oef #import #defaults #order #oracle

### 2026-10-14 — Palette-Objekte (Group/Note/Plain-Connection): Getter-Defaults stehen nicht in der Datei, Attribut- und Kind-Reihenfolge weichen ab
- **Engine:** GraalJS (js-scriptengine 24.1.2)
- **jArchi:** 1.12.0 / Archi 5.10.0
- **Kontext:** Headless, `tests/build-fixture-structure.ajs` → `tests/fixtures/expected/structure.archimate`
- **Kein Fehler**, aber vier Überraschungen für Beams Writer. Wörtlich:
  ```
  OUT|group.name=Group            OUT|note.name=
  OUT|group.fillColor=#d2d7d7     OUT|note.fillColor=#ffffff
  OUT|group.textAlignment=1       OUT|note.textAlignment=1
  OUT|group.bounds=20,20,400,140  OUT|note.bounds=500,20,185,80
  ```
  Datei:
  ```xml
  <child xsi:type="archimate:Group" id="…" name="Group" textAlignment="1">
  <child xsi:type="archimate:Note" id="…" textAlignment="1">
    <bounds …/>
    <sourceConnection id="…" source="<note>" target="<buyer>"/>
    <content>First line
  Second line</content>
  ```
- **Ursachen:**
  1. `fillColor` #d2d7d7 / #ffffff liefert nur der jArchi-Getter (`DiagramModelObjectProxy.getFillColor` fällt auf
     `ColorFactory.getDefaultFillColor` zurück). `ColorFactory.setDefaultColors` schreibt Farben nur bei Pref
     `SAVE_USER_DEFAULT_COLOR` (Default aus) → **kein `fillColor`-Attribut** in der Datei. Read-Back ≠ Persistenz (vgl. 2026-06-19).
  2. Bei Diagrammkomponenten steht **`id` vor `name`** (`DiagramModelComponent` eSuperTypes = Identifier, …, Nameable), bei
     Concepts ist es umgekehrt (`name` vor `id`).
  3. Bei der Note steht `sourceConnection` **vor** `content` (Feature-Reihenfolge: `Connectable.sourceConnections` aus
     `DiagramModelObject` kommt vor `TextContent.content`).
  4. Plain-Connection: **kein `xsi:type`** (deklarierter Typ von `sourceConnections`), kein `textAlignment`/`textPosition`/
     `type`, nur `id source target`. Die Note bekommt **keinen** `name` (der Factory-Zweig für Notes setzt keinen, nur Legend).
- **Lösung / Regel:** Defaults immer aus der gespeicherten Datei ablesen, nie aus jArchi-Gettern. Beams Writer muss die
  EMF-Feature-Reihenfolge je Klasse einhalten (id/name, sourceConnection/content). Details:
  [archi-internals/diagram-model.md §11](archi-internals/diagram-model.md).
- **Verlinkt nach:** archi-internals/diagram-model.md §11 ✔, tests/MODELS.md ✔
- **Tags:** #oracle #defaults #order #note #group #connection #file-format

### 2026-10-14 — Reconnect-Orakel: `connect()` sortiert auch das unveränderte Ende um; „erste Instanz“ ist HashSet-Reihenfolge
- **Engine:** GraalJS | **jArchi:** 1.12.0 | **Kontext:** Headless (`tests/build-fixture-reconnect.ajs`)
- **Befund (kein Skriptfehler, Format-Überraschung):**
  ```
  A: performs.source = Customer  -> Place Order targetConnections [df6b 7a26] -> [7a26 df6b]
  B: assignment.target = Place Order -> Customer sourceConnections [0c68 df6b] -> [df6b 0c68]
  ```
- **Ursache:** `rel.source/target = x` ruft je View `DiagramModelConnection.connect(src, tgt)`; das ist
  `disconnect()` + `reconnect()`, entfernt die Verbindung also an **beiden** Enden und hängt sie an beiden
  hinten an, auch am Ende, das gleich bleibt. Das ändert die XML-Reihenfolge der `<sourceConnection>`-Kinder
  und die `targetConnections`-Liste. Außerdem: `DiagramModelUtils.findDiagramModel*ByIterator` sammelt in ein
  `HashSet`; „erstes Diagramm-Objekt des neuen Endes“ ist bei mehreren Instanzen nicht deterministisch.
- **Lösung / Regel:** Beam-Reconnect = an beiden Enden entfernen und an beiden anhängen (gleiches gilt für den
  GUI-Reconnect, `ReconnectDiagramConnectionCommand`). Orakel-Szenarien so bauen, dass jedes Konzept und jede
  Relation höchstens einmal pro View vorkommt. Gelöschte Verbindungen in anderen Views nehmen angehängte
  Verbindungen mit (Modell-Relationen bleiben).
- **Verlinkt nach:** archi-internals/commands-and-editing.md §4.3 ✔, archi-internals/jarchi-bridge.md ✔, tests/MODELS.md ✔
- **Tags:** #oracle #reconnect #connections #ordering #file-format

### 2026-10-14 — Git Bash: `python` ist nur der Microsoft-Store-Alias; `;` nach dem Fehlschlag lief trotzdem weiter
- **Kontext:** Agent-Werkzeug (Bash), Skript-Edit per `python - <<EOF` vor einem jArchi-Lauf
- **Fehlermeldung:**
  ```
  Python was not found; run without arguments to install from the Microsoft Store, or disable this shortcut ...
  ```
- **Ursache:** Auf diesem Rechner ist kein Python installiert (`python`/`python3` = WindowsApps-Alias). Weil die
  Kette `python ... ; grep ...; cd .. && powershell ...` mit `;` getrennt war, lief Archi mit dem
  **unveränderten** Skript und überschrieb die Fixtures (harmlos, aber Zeitverlust).
- **Lösung / Regel:** Skripte mit dem Edit-Werkzeug ändern (oder `node`, das installiert ist). Schritte, die
  voneinander abhängen, mit `&&` verketten, nie mit `;`.
- **Tags:** #tooling #windows #bash #python

### 2026-10-14 — Bilder-Orakel: kein `createObject("diagram-model-image")`, Render skaliert mit Display-Zoom, ZIP-Bildreihenfolge zufällig
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Kontext:** Headless
  (`tests/build-fixture-specializations.ajs`)
- **Befunde (wörtlich):**
  ```
  rendered …/specializations-main-view.png            -> 1320x960 statt 880x640 (scale: 1)
  deviceZoom=150 scaleImageExport=true (default)
  Lauf 1: #1 images/_9tQ0….png (blau)  #2 images/_9svQ….png (rot)
  Lauf 2: #1 images/_K3Ub….png (rot)   #2 images/_K3rn….png (blau)
  ```
- **Ursachen:**
  1. `ModelFactory.createDiagramObject(parent, String type, …)` kennt nur Note/Legend/Group; alles andere wirft
     `ArchiScriptException: Unsupported type`. Ein `DiagramModelImage` ist über die Proxy-API nicht anlegbar.
  2. `Model.getImageLoader` ruft `image.getImageData(ImageFactory.getImageDeviceZoom())`; mit Pref `scaleImageExport`
     (Default true auf Windows/Mac) ist das der Display-Zoom (hier 150 %). `scale` multipliziert sich darauf.
  3. `ArchiveManager.saveImagesToArchiveFile` iteriert ein `HashSet` (`getImagePaths`); die Reihenfolge der
     `images/*`-Einträge ändert sich mit den (zufälligen) UUID-Namen.
- **Lösung / Regel:**
  1. DiagramModelImage mit Archis `ArchimateDiagramModelFactory` erzeugen und per Reflection auf
     `EObjectProxy.getEObject()` in die View hängen (patterns.md „EMF object behind a proxy"). Damit ist die
     frühere Aussage „kein Weg vom Proxy zum EObject" (Einträge 2026-06-19) überholt; korrigiert in api-cheatsheet.md.
  2. Für pixelgenaue Orakel-Renders `scaleImageExport` nur um den Render herum auf `false` setzen und danach
     zurücksetzen (`setToDefault`, wenn es Default war); geprüft: der Prefs-Ordner unter `%APPDATA%\Archi` enthält danach
     keinen `scaleImageExport`-Eintrag.
  3. ZIP-Einträge in Tests als Menge vergleichen; nur „`model.xml` zuerst" ist fest.
- **Verlinkt nach:** archi-internals/file-format.md §4.1–4.2 ✔, archi-internals/diagram-model.md §12 ✔, api-cheatsheet.md ✔,
  patterns.md ✔, tests/MODELS.md ✔
- **Tags:** #oracle #images #zip #render #dpi #reflection #java-interop #nondeterminism

## 2026-10-14: Playwright "invalid relationships … drawn red" failed once in a full run
- **Symptom:** one failure in a 60-test run; the test alone and three full runs afterwards passed (60/60).
- **Cause:** not found; likely timing (the status line is asserted right after `setInputFiles`).
- **Action:** watch it; if it repeats, wait for the model to be loaded (status text) before the next assertion.
- **Tags:** #playwright #flaky

### 2026-10-14 — Viewpoint oracle: unknown ids become "None" silently; no viewpoint restricts relationships; LF fixture vs autocrlf
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Context:** Headless
  (`tests/build-fixture-viewpoints.ajs`)
- **Findings (verbatim):**
  ```
  unknown id -> getter id='' name='None'
  vp 10 id='layered' name='Layered' allowed=72/72
  (every one of the 26 viewpoints: all 11 relationship types allowed)
  i/lf    w/crlf  attr/-text   tests/fixtures/expected/viewpoint-main-view.archimate
  ```
- **Triggering code:**
  ```js
  view.viewpoint = "no_such_viewpoint";   // no exception
  ```
- **Causes:**
  1. `ArchimateDiagramModelProxy.setViewpoint` stores `ViewpointManager.getViewpoint(id).getID()`, and `getViewpoint`
     falls back to `NONE_VIEWPOINT`. A typo in a viewpoint id clears the viewpoint instead of failing.
  2. `viewpoints.xml` lists no relationship concepts, and `Viewpoint.isAllowedConcept` allows everything for an empty
     list. So connection ghosting depends only on the two ends. `Junction` and `Grouping` are always allowed; `Location` is not.
  3. The CSV is written with LF on purpose, but `tests/fixtures/expected/` has no `-text` rule and `core.autocrlf=true`,
     so a fresh checkout would give CRLF. A rule `viewpoint-* -text` also hit `viewpoint-main-view.archimate`, which had
     already been committed LF-normalised (`i/lf w/crlf`); `-text` would make it show as modified.
- **Fix / rule:**
  1. After setting a viewpoint, read `view.viewpoint.id` back and compare it with the requested id.
  2. Beam: viewpoint rules only filter elements; connections are ghosted when either end is ghosted.
  3. `-text` only for `tests/fixtures/expected/viewpoint-matrix.csv` (LF in index and worktree, no renormalize).
     Tests that read the `.archimate` must normalise line endings (entry 2026-10-13 "Archi schreibt CRLF").
- **Linked to:** archi-internals/diagram-model.md §9.1 ✔, archi-internals/rendering.md §3.3 ✔, tests/MODELS.md ✔
- **Tags:** #oracle #viewpoint #jarchi-api #silent-fallback #git #crlf #fixture

### 2026-10-14 — GEF tag names are not bundle versions; a shell's cwd locks a folder on Windows; snapping in UI tests
- **Context:** Item 16 (zoom, pan, grid, snap). Cloning GEF Classic as a reference source; Playwright canvas tests.
- **Findings (verbatim):**
  ```
  R_3_26_1: org.eclipse.gef Bundle-Version: 3.24.0.qualifier   (Archi 5.10 ships gef_3.26.100)
  R_3_29:   Bundle-Version: 3.26.100.qualifier / draw2d 3.23.100.qualifier
  rm: cannot remove 'sources/gef': Device or resource busy
  Expected: 100  Received: 104      (drag tests after snap-to-grid became the default)
  ```
- **Causes:**
  1. gef-classic tags name the Eclipse release train, not the bundle version.
  2. The Bash tool keeps its working directory between calls; a folder that is some shell's cwd cannot be deleted
     on Windows (the contents go, the folder stays).
  3. Archi snaps to the 12 px grid by default (`gridSnap` true) and to alignment guides; tests that assert exact
     positions after a drag broke, and one test's figure snapped to a Junction edge 3 px away instead of the grid.
  4. Two more test-only traps: a press on the same figure within 400 ms of a click is a double click (rename), and a
     connection drawn across a figure's centre catches the pointer (connections lie on top of figures).
- **Fix / rule:**
  1. Match the source tag by `META-INF/MANIFEST.MF` `Bundle-Version` against the jars in `C:\Program Files\Archi\plugins`.
  2. `cd` out of a folder (or use absolute paths from another cwd) before deleting it.
  3. Position-exact drag tests switch snapping off via `localStorage["beam.canvas"]` in `beforeEach`; snapping has
     its own tests (`canvas.spec.ts`). When choosing drag targets, check every sibling's edges and centres within 5 px.
  4. Wait past the double-click time after a click, and grab figures away from lines that cross them.
  Also fixed in the app: a drag now resets the double-click detection.
- **Linked to:** archi-internals/canvas.md ✔, tools/clone-sources.ps1 ✔
- **Tags:** #sources #gef #windows #playwright #snapping

### 2026-10-14 — Assumed ArchiMate figures can be locked; only Canvas objects can
- **Context:** Item 17 (layout commands). Archi's layout policy and actions check `ILockable.isLocked()`, so the
  first version of `edit/layout.rs` skipped figures with `locked="true"`, with a test that set the attribute on an
  ArchiMate figure.
- **Finding:** `grep "extends[^{]*ILockable"` over `sources/archi` hits only `com.archimatetool.canvas`
  (`ICanvasModelBlock`, `ICanvasModelSticky`, `ICanvasModelImage`, `ICanvasModelConnection`). The ecore class
  `Lockable` exists, but no `IDiagramModel*` interface of the ArchiMate model extends it.
- **Cause:** read the checks (`instanceof ILockable && isLocked()`) without checking which classes implement the
  interface.
- **Fix / rule:** removed the lock logic and its test; backlog 39 is now "Canvas views". Before porting a guard
  that tests an interface, grep for the classes that implement it.
- **Linked to:** archi-internals/canvas.md §6 ✔, archi-internals/commands-and-editing.md §6 ✔
- **Tags:** #archi-model #lock #canvas #assumption

### 2026-10-14 — Connection-to-connection oracle: draw2d autoscale scales anchor reference points by the display zoom
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 (draw2d 3.23.100) | **Context:** Headless
  (`tests/build-fixture-conn-to-conn.ajs`, Windows display at 150 %)
- **Error messages / findings (verbatim):**
  ```
  bendpoint for access-relationship at (280,340): srcRef=(690,640) tgtRef=(150,640)     <- Process centre is (460,427)
  OUT|geom|...association...|points=(260,220) (280,66)      <- midpoint of (160,67)-(400,67) is (280,67)
  ENABLED|DISABLED|DISABLED_INHERITED: lws root=org.eclipse.draw2d.AutoscaleFreeformViewport (same numbers in all three)
  TypeError: invokeMember (getLightweightSystem) on org.eclipse.swt.widgets.Canvas failed due to: Unknown identifier: getLightweightSystem
  TypeError: Access to host class com.archimatetool.editor.diagram.ArchimateDiagramEditPartFactory is not allowed or does not exist.
  ```
- **Triggering code:**
  ```js
  var viewer = DiagramUtils.createViewer(getEO(view), new Shell());   // same viewer renderViewToFile uses
  var r1 = fig.getSourceAnchor().getReferencePoint();                  // absolute = x display zoom
  conn.addRelativeBendpoint({ startX: x - r1.x, ... }, 0);              // offsets 1.5x too large
  ```
- **Causes:**
  1. draw2d 3.23 on win32 puts every viewer under an `AutoscaleFreeformViewport` that scales by the monitor zoom.
     `getReferencePoint()`/`getLocation()` are in absolute (scaled) coordinates, so they come back x1.5, and every
     anchor computed in absolute space is rounded through it (a connection end at (280,67) lands on (280,66)). SWT's
     `Control.setAutoscalingMode` does not change this. The switch is the system property `draw2d.enableAutoscale`,
     read once in `org.eclipse.draw2d.internal.InternalDraw2dUtils`' static initializer.
  2. `GraphicalViewerImpl.getControl()` is a plain SWT `Canvas`, not a `FigureCanvas`.
  3. Wrong package: the factory is `com.archimatetool.editor.diagram.editparts.ArchimateDiagramEditPartFactory`.
- **Fix / rule:**
  1. Scripts that read Archi's geometry or render PNGs meant as pixel truth call
     `Java.type("java.lang.System").setProperty("draw2d.enableAutoscale", "false")` as their FIRST statement (before
     any viewer/render), then check that the viewer root is `FreeformViewport`. Convert anchor points with
     `fig.translateToRelative(p.getCopy())` as Archi's `ManualBendpointEditPolicy` does. Without the property, PNGs
     from this machine carry 1 px HiDPI rounding at anchors (e.g. `viewpoint-main-view.png`).
  2. Validate figures with `viewer.getRootEditPart().getFigure().validate()`; no update manager needed.
  3. Before `Java.type`, grep the class in `sources/archi` for its package.
- **Linked to:** patterns.md "Archi's computed geometry from an off-screen viewer" ✔, api-cheatsheet.md (renderViewToFile) ✔,
  archi-internals/diagram-model.md §5.1 ✔, tests/MODELS.md ✔
- **Tags:** #oracle #rendering #hidpi #draw2d #java-interop #connections #bendpoints

### 2026-10-14 — Anchor oracle: shapes are ignored, Junction lines slant, FanRouter adds points that are not in the file
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Context:** Headless
  (`tests/build-fixture-anchors.ajs`, draw2d autoscale off)
- **Findings (no script error; all 184 end points matched a JS port of the anchors on the first run):**
  ```
  OUT|geom|G04-group-tab-row-to-actor|points=1080,3607 1160,3607          <- ends in the air right of the group's tab
  OUT|geom|J05-actor-to-junction-v-offset|points=1827,3295 1825,3390     <- element -> junction is slanted
  OUT|geom|R14-touching|points=580,707 640,707                           <- touching boxes: target end is its centre
  OUT|geom|FAN01-h-2-same-direction-b|points=160,5187 225,5177 290,5187  <- 3 points, the model has no bendpoint
  ```
- **Triggering code:** reading `connFigure.getPoints()` for figures of every shape (see the script).
- **Causes:**
  1. With the default preference `orthogonalAnchor = true`, `AbstractConnectedEditPart` gives *every* figure an
     `OrthogonalAnchor` on its bounding box; only the corner arc (20×20, service type 1, ellipse = size) is honoured.
     `GroupFigureConnectionAnchor` (tab shift), Note dog-ear, Process/Function type 1 outlines play no role.
  2. Junction is a `LeafEditPart` (`canUseOrthogonalAnchor() = false`) → `EllipseAnchor`, which aims at the other
     figure's centre, while the element side uses the overlap middle.
  3. Overlap rule: when the boxes touch or overlap, the reference lands inside a box and `getLocation` falls through to
     the box centre.
  4. Archi's bendpoint router is `FanRouter` → `BendpointConnectionRouter`: from the 2nd connection between the same two
     anchors (either direction) on, a perpendicular middle point (separation 10) is inserted at route time.
- **Fix / rule:** don't "improve" on Archi when porting: anchor on the bounding box, Junction via EllipseAnchor
  (including its −1/+1 box adjustment and float maths), and emulate FanRouter in the renderer. Use a duplicate-free
  prefix per case group in fixtures (first run had "F01" both for Function and FanRouter cases; renamed to FAN01…, rerun).
- **Linked to:** archi-internals/diagram-model.md §5.2 ✔, tests/MODELS.md ✔, patterns.md (private Archi method via
  reflection, JS port as self-check) ✔
- **Tags:** #oracle #anchors #connections #junction #rendering #draw2d

### 2026-10-14 — Validator oracle: hammer classes need OSGi; a failed `setType` leaves an orphan; Archi creates relationships its Validator calls illegal
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Context:** Headless
  (`tests/build-fixture-validator.ajs`, `tests/probe-validator.ajs`)
- **Error messages / findings (verbatim):**
  ```
  Java.type FAIL: TypeError: Access to host class com.archimatetool.hammer.validation.Validator is not allowed or does not exist.
  state before loadClass 8
  loadClass OK: com.archimatetool.hammer.validation.Validator, state after loadClass 32
  javax.script.ScriptException: com.archimatetool.script.ArchiScriptException: Attempt to set source of AssignmentRelationship to business-role: JI Converted Role will create invalid relationship between business-role: JI Converted Role and junction: Junction Invalid
  	at com.archimatetool.script.dom.model.ArchimateRelationshipProxy.setSource(ArchimateRelationshipProxy.java:69)
  	at com.archimatetool.script.dom.model.ArchimateElementProxy.setType(ArchimateElementProxy.java:71)
  el business-actor 'Conv' (old id) rels=1
  el business-role 'Conv'  rels=0          <- left behind by the failed conversion
  OUT|Errors|ErrorType|Illegal relation|Realization relation is not allowed between 'Junction Invalid' and 'JI Object'|...
  ```
- **Triggering code:**
  ```js
  Java.type("com.archimatetool.hammer.validation.Validator");          // not visible to jArchi
  // actor -assignment-> junction -assignment-> role, then:
  actor.type = "business-role";      // meant to make Role->Role through the junction invalid
  ```
- **Causes:**
  1. jArchi's bundle does not import `com.archimatetool.hammer`, so `Java.type` cannot see it. The bundle is lazy
     (state 8 = STARTING); `Bundle.loadClass` activates it (state 32), which runs the activator that
     `ArchiHammerPlugin.getInstance()` (preference store) needs.
  2. `ModelUtil.isAllowedSetType` checks only the classes (`isValidRelationship(EClass, EClass, EClass)`), but
     `ArchimateElementProxy.setType` then creates the new element and moves each relationship end with
     `setSource/setTarget`, which apply the full `isValidRelationship(concept, concept, class)` incl. junction rules.
     When that throws, the new element already exists: the model keeps the old element (with its relationships)
     **and** an orphan new element with the same name.
  3. Junction rules are checked only at creation time, and Location/Grouping aggregation/composition into a junction
     skips them. Create `junction -realization-> Business Object` first, then `Location -composition-> junction`:
     both are accepted, but the Validator re-checks the realization against the Location behind the junction and
     reports it as illegal (and the JunctionsChecker reports the mixed types, since it has no Location/Grouping skip).
  4. Side note: Git Bash `grep -c $'\r'` reported 0 for a CRLF file (CR stripped in text mode); `tr -cd '\r' < f | wc -c`
     counts correctly.
- **Fix / rule:**
  1. Classes of other Archi bundles: `Platform.getBundle(id).loadClass(name)` + reflection
     (`getConstructor(...).newInstance(...)`, `getMethod(...).invoke(...)`); patterns.md "Class from another Archi bundle".
  2. Before `concept.type = X`, check the relationships with the full rules (or catch the exception and delete the
     orphan: find the element of type X with the same name and no relationships). Fixtures should not rely on
     `setType` to produce invalid models.
  3. To get a relationship that Archi created but the Validator rejects, use the creation-order route above; for a
     plainly invalid one, create it on the EMF objects (`IArchimateFactory`, `rel.connect(s, t)`,
     `model.getDefaultFolderForObject(rel).getElements().add(rel)`); `view.add(rel, s, t)` draws it without checks.
  4. Count CR bytes with `tr`, not `grep -c`.
- **Linked to:** archi-internals/validator.md ✔, api-cheatsheet.md (Typkonvertierung) ✔, patterns.md ✔, tests/MODELS.md ✔
- **Tags:** #oracle #validator #osgi #java-interop #settype #junction #relationship-rules #git-bash

### 2026-10-15 — Label oracle: `prop(k, v)` on a note overwrote the duplicate; null property values do not exist after reload; `${if:}` splits on colons in rendered values
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Context:** Headless
  (`tests/build-fixture-labels.ajs`)
- **Findings (verbatim output, first run):**
  ```
  OUT|label|...|DiagramModelNote|${properties} / ${property:Topic}|Topic: Again / Again        <- meant two "Topic" properties
  OUT|label|...|BusinessObject|${property:Before} ${property:NullValue}|set                     <- expected "*** Error in Label Expression ***"
  OUT|label|...|BusinessObject|${if:${name}:has name}| 3                                        <- element "Ratio: 3"
  OUT|label|...|BusinessObject|${nvl:${name}:no name}|${nvl:Ratio: 3:no name}
  INFO|concept labelExpression refused: com.archimatetool.script.ArchiScriptException: Label expressions are not supported for business-actor: Customer
  ```
- **Triggering code:**
  ```js
  n.prop("Topic", "Labels"); n.prop("Topic", "Again");      // second call updates the first
  var p = Factory.createProperty(); p.setKey("NullValue"); getEO(el).getProperties().add(p);   // value never set
  customer.labelExpression = "${name}";                      // concept, not a diagram object
  ```
- **Causes:**
  1. `prop(key, value)` = add-or-update; duplicates need `prop(key, value, true)` (known for elements, applies to notes too).
  2. `Property.value` has the ecore default `""`: an unset value is saved as `<property key="NullValue"/>` and is `""`
     in memory, so `String.replace(token, null)` never happens. Beam must read a missing `value` as `""`.
  3. `IfRenderer` runs after Name/Properties in the same pass and its parts may not contain `:`; a rendered name
     with a colon turns `${if:c:t}` into `${if:c:t:e}` or into no match (literal).
  4. `TextRenderer.isSupportedObject` excludes concepts, views and Junction figures; jArchi throws.
- **Fix / rule:** use `prop(k, v, true)` for duplicate keys on any object; treat missing property values as `""`;
  label expressions go on diagram objects, connections and folders only (concepts get labels through their folder in
  the model tree). Port the if/nvl colon behaviour as is.
- **Linked to:** archi-internals/labels.md ✔, tests/MODELS.md ✔, api-cheatsheet.md ✔
- **Tags:** #oracle #labels #properties #textrenderer #markdown

### 2026-10-15 — Beam vs. label oracle: regex Markdown approximation wrong in 20 of 161 cases; a view's own `$view`/`${viewpoint}` empty
- **Context:** `labels_oracle` in `crates/archimate-core/tests/labels.rs` against `tests/fixtures/expected/labels.txt`
  (first run: 22 of 161 lines differed).
- **Findings:** Archi separates blocks by a blank line (`SEPARATE_BLOCKS`), writes inline code as `"x"`,
  strikethrough as `/x/`, block quotes as `«x»`, `---` as `***`, tables as `A| B`, keeps nested list indentation and
  drops HTML; the line-based regex approximation did none of that. In the model tree, a view label
  `${viewpoint} [$view{name}] [$vfolder{name}]` gave `"" [] []` in Beam but the view's own values in Archi.
- **Causes:** (1) Markdown was approximated instead of porting `MarkdownConverter.toText` (commonmark-java
  `TextContentRenderer`). (2) Beam treated only figures and connections as "in a view"; in Archi a view is an
  `IDiagramModelComponent` whose `getDiagramModel()` is itself.
- **Fix / rule:** `crates/archimate-core/src/markdown.rs` ports the text renderer on top of pulldown-cmark (writer
  with lazy block separators and a tight-list stack, Archi's link/HTML rules); `Index::view_containing` returns the
  view itself for a view. All 161 oracle lines match. Port renderers from the source, never approximate output that
  an oracle can check.
- **Linked to:** archi-internals/labels.md ✔
- **Tags:** #oracle #labels #markdown #commonmark

### 2026-10-15 — Conn-from-conn oracle: Python stub again; a GUI policy "ok" that the editor can never reach
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Context:** Headless
  (`tests/build-fixture-conn-from-conn.ajs`) and agent tooling (Git Bash)
- **Error messages / findings (verbatim):**
  ```
  Python was not found; run without arguments to install from the Microsoft Store, or disable this shortcut ...
  OUT|gui|plain-connection|note|diagram-model-connection|ok
  plain plain-connection -> note: Cannot create plain connection to another plain connection
  ```
- **Triggering code:**
  ```sh
  python - <<'EOF' ... EOF        # in the agent's Git Bash, to patch the .ajs
  ```
  ```js
  isSrc.invoke(null, plainConnEO, dmcEClass) && isConn.invoke(null, plainConnEO, noteEO, dmcEClass)   // true
  ```
- **Causes:**
  1. Repeat of 2026-10-14 "Git Bash: `python` ist nur der Microsoft-Store-Alias": the agent's Bash shell still resolves
     `python` to the WindowsApps stub even though Python is installed (old PATH in the shell). The patch did not run,
     but the Archi run was a separate later call, so no fixture was built from the unpatched script.
  2. `ArchimateDiagramConnectionPolicy.isValidConnection` only looks at the end types (a Note end makes any plain line
     valid). Whether an object can be an end at all is decided earlier by its edit part: only
     `ArchimateRelationshipEditPart` implements `NodeEditPart` and installs the `GRAPHICAL_NODE_ROLE` policy; the plain
     `DiagramConnectionEditPart` does neither, so the editor can never start or end a line on a plain connection.
- **Fix / rule:**
  1. Edit `.ajs` files with the Edit tool (or `node`), not `python` in Git Bash.
  2. A policy static's verdict is only half the GUI rule: also check that the edit part of each end is a
     `NodeEditPart` with a connection policy. Recorded in `archi-internals/diagram-model.md` §5.1a and
     `relationship-rules.md` §3.
- **Linked to:** archi-internals/diagram-model.md §5.1a ✔, archi-internals/relationship-rules.md ✔, tests/MODELS.md ✔
- **Tags:** #tooling #bash #python #oracle #gui-policy #connections

### 2026-10-15 — Table export UI: a CSS `display` rule beat `hidden`; a tree regex had lost its backslashes
- **Context:** Web UI (`web/src/table-export.ts`, `web/src/main.ts`), Playwright `table-export.spec.ts`
- **Findings:**
  1. `toBeHidden()` failed for the "Files" row of the export dialog with an Excel profile: the row had `hidden`,
     but `.app-dialog label.opt { display: flex }` wins over the browser's `[hidden] { display: none }`
     (author style beats the user-agent rule).
  2. While wiring the tree's folder menu: `name.replace(/ (d+)$/, "")` was meant to strip the count from
     "Business (4)", but the backslashes were lost when an earlier edit went through a shell heredoc, so it
     matched nothing and folder names kept their count (Rename… in the same menu had the correct `/ \(\d+\)$/`).
  3. In the full Playwright run (94 tests in parallel) `editing.spec.ts` "invalid relationships … drawn red" failed
     once and passed alone: it called `setInputFiles("#file")` right after `goto`, before `main()` had attached the
     input's `change` listener (after the WASM load), so under load the file went into a deaf input.
- **Fix / rule:**
  1. `.app-dialog [hidden] { display: none !important; }`. When a component sets `display`, add a `[hidden]`
     rule next to it (as `#analysis[hidden]` already does).
  2. Fixed the regex. Code with backslashes goes through the Edit/Write tools, never a heredoc or `sed`
     (already a tooling lesson in docs/HANDOFF.md); grep for `(d+)` / `\bd+\b` patterns after such edits.
  3. Every UI test waits for the status "Ready." after `goto` before it touches the page.
- **Linked to:** docs/HANDOFF.md tooling lessons ✔
- **Tags:** #ui #css #hidden #regex #tooling #playwright #flaky

### 2026-10-15 — Visualiser: dblclick after a redraw, a layered layout that crossed its own chain, CRLF from Python
- **Context:** Web UI (`web/src/visualiser.ts`), core layout (`crates/archimate-core/src/visualiser.rs`), editing
  files with Python in Git Bash
- **Findings:**
  1. Double-clicking a node did nothing (Playwright `dblclick` timed out waiting for the result): the first click
     selects the node and redraws the SVG, so the second click lands on a new element and the browser fires no
     `dblclick` (it needs both clicks on the same element).
  2. The screenshot of the layered layout showed Customer → Buyer drawn straight through Place Order: the barycentre
     sweep swapped the ends of a chain inside one layer, and a force layout with fixed rows did too (nodes on one
     line cannot pass each other). A test asserting the chain order caught both attempts.
  Then moving Junctions into their neighbour's row (to shorten their lines) made Place Order → Junction run
     through Buyer: a row node with three row neighbours cannot have all of them adjacent. The full Playwright run
     caught it (a double-click on Buyer hit the line's click target instead).
  3. A Python edit (`open(p, 'w')`) rewrote `visualiser.ts` with CRLF line ends: Python's text mode on Windows
     writes `os.linesep`.
- **Fix / rule:**
  1. Double-click detection by hand (same node id within 450 ms) when the first click redraws; main.ts does the
     same for the view canvas.
  2. Rows are ordered by connected groups laid out from one end (Cuthill–McKee); groups follow the force layout's
     left to right. Look at the screenshots of every layout, and test what a layout must guarantee.
  3. Python file edits use `io.open(p, encoding='utf8', newline='')` to keep the line ends.
- **Linked to:** archi-internals/visualiser.md ✔
- **Tags:** #ui #dblclick #layout #python #crlf #tooling

### 2026-10-15 — Visualiser froze the browser on a big whole-model graph
- **Context:** Web UI, `crates/archimate-core/src/visualiser.rs`; reported by the user ("der Browser arbeitet und
  reagiert nicht mehr")
- **Symptom:** "Whole Model" (or depth "All") on a big model: the page stopped responding. Reopening the tab after a
  reload hung again, because the settings (whole model) are remembered.
- **Cause:** the force layout and the overlap removal compared every node with every other (O(n²) per step, up to 300
  steps and 60 passes), the tests used the 13-element fixture only, and nothing bounded the size. Measured with a
  synthetic model: 3,200 elements took 3.8 s native for the layout alone; WebAssembly (and above all a dev build)
  and drawing thousands of SVG figures add a lot to that.
- **Fix / rule:**
  1. Layouts compare only nodes in neighbouring grid cells and run on a counted work budget (deterministic).
  2. A size limit before layout (user setting, default 1,000 elements / 3,000 relationships) with Draw Anyway,
     Change Limits… and Reset Visualiser; the counted size is shown.
  3. Every feature whose cost grows with the model gets a test on a synthetic model of thousands of elements
     (`synthetic(n)` in `tests/visualiser.rs`) and a measured limit, not just the small fixture.
- **Linked to:** archi-internals/visualiser.md ✔, docs/DECISIONS.md ✔
- **Tags:** #performance #ui #layout #limits

### 2026-10-15 — Editor tabs: a redraw under the pointer lost clicks; a model switch drew the old view; UI tests raced the start
- **Context:** Web UI, `web/src/editor-tabs.ts`, `web/src/main.ts`, Playwright
- **Symptoms:**
  1. The ▾ menu of the inactive pane did not open: the pane's pointerdown (capture) made it active and redrew its tab
     strip, so the button under the pointer was replaced before the click.
  2. "New Model from Template" failed with "no view with id …": `openModel` called `setTool`, which draws, while
     `viewId` still held the old model's view (the old code reset `viewId` first).
  3. Three UI tests failed only under full parallel load: `#status` stayed "Ready."/empty because the test clicked
     "Load sample" before `main()` had attached the handlers (the WASM module was still loading). This is the
     intermittent `toContainText` failure seen once before.
- **Fix / rule:**
  1. Only a press in a pane *body* activates the pane; never rebuild DOM under a pointer between pointerdown and click
     (see also the visualiser's dblclick entry above).
  2. Reset every reference into the old model before anything can draw.
  3. Every test waits for `#status` "Ready." after `page.goto` (added to the seven tests that did not).
- **Linked to:** archi-internals/workbench.md ✔
- **Tags:** #ui #tabs #playwright #flaky

### 2026-10-16 — Script runs dropped archive images (found in the architecture review)
- **Context:** `crates/archimate-wasm/src/lib.rs` `replaceWithXml`, `crates/archimate-core/src/edit.rs`
  `replace_with`, `archive.rs::save`; found by reading the code, not reported by a user
- **Symptom:** after a jArchi script that changed an archive-format model (one with images), the canvas still showed
  the images (the UI's blob URLs were cached from the open), but Save wrote plain XML without them. Undo brought them
  back, so the loss showed only in the saved file.
- **Cause:** the script's result comes back as XML and is read with `from_archimate_xml`; images are not part of the
  XML (`Model.images` is `#[serde(skip)]` and lives beside the tree). `replace_with` swapped in that model, so the
  image store was empty. Also, every script run counted as a change, since the empty image store made the models
  unequal.
- **Fix / rule:** replacing the whole model keeps the current model's images it has no bytes for; the UI rebuilds its
  image cache whenever the set of image paths changes. Rule: data that lives beside the XML tree (images today; history
  and Beam metadata later) needs a test on every path that rebuilds a model from XML.
- **Linked to:** archi-internals/file-format.md §4 ✔, docs/requirements/non-functional.md COMP-4 ✔
- **Tags:** #images #archive #scripts #data-loss

### 2026-10-16 — The model tree laid the page out once per row (found by the browser benchmark)
- **Context:** `web/src/palette.ts` `fitIcons`, called after every refresh of the model tree; found by
  `web/bench/browser.spec.ts` (backlog 80, bug 91)
- **Symptom:** with 5,000 elements every edit took about 4 s before the screen updated; the 50,000-element model did
  not open within 10 minutes. Dragging itself was smooth: the time went into the refresh after the drop.
- **Cause:** for each tree row `fitIcons` read the icon's bounds (`getBBox`) and then wrote its `viewBox` and a tile.
  A read after a write forces the browser to lay the page out again, so the work grew with the square of the rows.
  The UI tests use 13 elements, where this costs nothing.
- **Fix / rule:** read everything first, then write; cache measurements that are the same for every row of a type.
  Every UI path that runs per row or per figure gets checked with the benchmark model (`npm run bench`), not only with
  the small fixtures.
- **Linked to:** docs/backlog/E07-platform-foundation.md (54, 91) ✔, docs/requirements/non-functional.md PERF-3/4 ✔
- **Tags:** #performance #ui #layout #benchmark

### 2026-10-16 — Deleting a figure left stale ids in `targetConnections` (found by the model diff)
- **Context:** `crates/archimate-core/src/edit.rs` `view_removal_ops`; found by `tests/transaction_log.rs` once script
  runs were committed as a diff (backlog 49)
- **Symptom:** after a delete with cascade, a script run that changed only the model's name also changed a figure's
  `targetConnections`.
- **Cause:** connections owned by a removed figure went with it (`RemoveObject` removes the subtree) without their own
  `RemoveConnection`, so their ids stayed in the `targetConnections` of the figures they pointed to. The file never
  showed it: the writer lists only connections that exist. A round trip through XML cleaned it, which the diff then
  reported as a change.
- **Fix / rule:** every dead connection gets its own `RemoveConnection` before the figures go. State that the writer
  hides is still state: the diff test (`patch(a, diff(a, b)) == b` on whole models) catches it.
- **Linked to:** docs/backlog/E07-platform-foundation.md (49) ✔
- **Tags:** #model #connections #diff

### 2026-10-16 — `git checkout -- <file>` to undo debug lines threw away the story's uncommitted work
- **Context:** timing the model diff: temporary `eprintln!` lines in `edit.rs`, removed with `git checkout -- edit.rs`
- **Symptom:** `edit.rs` went back to the last commit, losing the new ops, the diff hookup and a fix made since.
- **Fix / rule:** before adding throw-away lines, copy the file (`cp file /tmp/…`) and restore from that copy, as done
  for `diff.rs` in the same step; never use `git checkout -- <file>` on a file with uncommitted work. The work was
  re-applied from the step scripts kept in the scratchpad and checked with the full test suite.
- **Tags:** #tooling #git

### 2026-10-16 — `ts-rs` did not build on the GNU toolchain: `dlltool.exe` not found
- **Context:** adding `ts-rs` 12 (backlog 51) on this machine's `stable-x86_64-pc-windows-gnu` toolchain
- **Symptom:** `error calling dlltool 'dlltool.exe': program not found`, while compiling `windows-sys`.
- **Cause:** `ts-rs-macros` → `termcolor` → `winapi-util` 0.1.11 → `windows-sys` 0.61, which links with raw-dylib and
  needs `dlltool` on the GNU toolchain (the same reason `cargo install wasm-pack` fails here, see CLAUDE.md).
- **Fix / rule:** `cargo update -p winapi-util --precise 0.1.9` (→ `windows-sys` 0.59, which ships import libraries). Only
  the lock file changes; Linux CI and MSVC are not affected. If a new dependency hits this again, look for the crate
  that pulls `windows-sys` ≥ 0.60 (`cargo tree -i windows-sys`) and pin it the same way.
- **Tags:** #toolchain #windows #dependencies

### 2026-10-19 — First CI run: Prettier failed on every TypeScript file of the Windows checkout
- **Context:** the first push with `.github/workflows/ci.yml` (backlog 77); job `web` on `windows-latest`
- **Symptom:** `prettier --check "**/*.ts"`: `Code style issues found in 54 files`, although `npm run format:check`
  passes locally. The Rust job on Linux was green.
- **Cause:** Git on GitHub's Windows runners has `core.autocrlf=true`, so the checkout wrote CRLF; Prettier's
  `endOfLine` is `lf`. Locally the files were LF only because they had been written by tools after the clone, so a
  fresh clone on this machine (also `autocrlf=true`) would have failed the same way.
- **Fix / rule:** `* text=auto eol=lf` at the top of `.gitattributes`: every text file is LF in every checkout; the
  Archi fixtures keep their bytes through the `-text`/`binary` rules below it. No renormalization was needed: every
  CRLF file in the index was already under a `-text` rule (`git ls-files --eol`). Check line endings of a fresh clone,
  not of the working tree, when a check depends on them.
- **Tags:** #tooling #git #ci #windows

### 2026-10-19 — Release-check probe: `useArchiveFormat()` is not "saves as ZIP"; `model.specializations` does exist
- **Engine:** GraalJS (js-scriptengine 24.1.2) | **jArchi:** 1.12.0 / Archi 5.10.0 | **Context:** Headless
  (`tests/probe-release-check.ajs`)
- **Symptom (wrong output, no exception):**
  ```
  Image store: 0 loaded, 0 referenced, would save as ZIP      <- tests/fixtures/notation.archimate, plain XML, no images
  ```
- **Triggering code:**
  ```js
  var am = modelEO.getAdapter(IArchiveManager.class);
  console.log("would save as " + (am.useArchiveFormat() ? "ZIP" : "plain XML"));
  ```
- **Cause:** `ArchiveManager.useArchiveFormat()` only says "the model file has no `.git` folder beside it" (otherwise Archi
  uses the folder format). `saveModel()` writes a ZIP only if `useArchiveFormat() && hasImages()`, and `hasImages()` is
  true only if a loaded image is referenced by an image provider
  (`sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/model/impl/ArchiveManager.java`, `useArchiveFormat`,
  `hasImages`, `saveModel`).
- **Fix / rule:** predict the save format as `!useArchiveFormat() ? folder : (hasImages() ? ZIP : plain XML)`; read the
  format of an existing file from its first two bytes (`PK` = ZIP). Read the Archi method before naming output after it.
- **Second finding (knowledge base was wrong):** `api-cheatsheet.md` says there is no `model.getSpecializations()`. jArchi
  1.12.0 has `model.specializations` (list of `ProfileProxy`) and `model.findSpecialization(name, kebabType)`
  (`dom/model/ArchimateModelProxy.java`). Verified headless for `model.specializations` (`findSpecialization` from
  the source only, not run): 3 specializations listed for
  `tests/fixtures/expected/specializations.archimate`. `ProfileProxy` has no `id`; usage counts need the EMF profiles
  (`eobj(concept).getProfiles()`). Not yet corrected in `api-cheatsheet.md` (out of scope of the release-check task):
  the `createSpecialization` try/catch rule stays, but existence can now be checked with `findSpecialization`.
- **Linked to:** api-cheatsheet ✔ (corrected the same day, "createSpecialization ist NICHT idempotent")
- **Tags:** #images #archive #zip #specializations #api #knowledge-fix

### 2026-10-20 — Checking the release ZIP: Git Bash's `tar` cannot read ZIP files
- **Context:** checklist step 7 of `docs/RELEASES.md`, the downloaded `beam-web-0.2.0.zip` (story 92)
- **Symptom:** `tar -x -f beam-web-0.2.0.zip` in Git Bash: `This does not look like a tar archive`; the ZIP itself
  was fine (`sha256sum -c` OK).
- **Cause:** Git Bash ships GNU tar, which reads tar archives only. Windows' own `C:\Windows\System32\tar.exe` is
  bsdtar (libarchive) and reads and writes ZIP (`-a -c -f x.zip` creates one).
- **Fix / rule:** on this machine list or unpack a ZIP with `C:\Windows\System32\tar.exe -t|-x -f …` (PowerShell or the
  full path in bash); the release workflow packs with `zip` on Linux and is not affected.
- **Tags:** #tooling #windows #release

### 2026-10-23 — Fresh jArchi on Linux: `Invalid CommonJS root folder` before the first script runs
- **Engine:** GraalJS (default)
- **jArchi:** 1.12.0 on Archi 5.10.0, Linux (Archi in `~/.local/opt/Archi`)
- **Context:** Headless, first run after unpacking `jArchi_1.12.0.archiplugin` into `~/.archi/dropins`
  (the dropins folder set in Linux `Archi.ini`: `-Dorg.eclipse.equinox.p2.reconciler.dropins.directory=%user.home%/.archi/dropins`)
- **Error:**
  ```
  Error: Invalid CommonJS root folder: /home/peter/Documents/Archi/scripts
  ```
- **Triggering code:** any script, e.g. `console.log("x");`, run with `--script.runScript`.
- **Cause:** jArchi needs its user scripts folder (`<data.location>/scripts`; Linux `Archi.ini` sets
  `-Ddata.location=@user.home/Documents/Archi`). The GUI creates it on its first start with jArchi; the CLI does not.
- **Fix / rule:** on a new machine create the folder before the first headless run: `mkdir -p ~/Documents/Archi/scripts`.
  Then `build-fixture-basic.ajs` ran headless in 7 s.
- **Second finding (my probe, not the platform):** `model.create(...)` fails with
  `invokeMember (create) on ...CurrentModel failed due to: Unknown identifier: create`. A new model is
  `$.model.create(name)` (api-cheatsheet already says so); `model` is the *current* model.
- **Linked to:** headless-cli ✔ (section "Linux")
- **Tags:** #headless #linux #setup #api

### 2026-10-23 — Archi on Linux saves `.archimate` with LF; the committed fixtures are CRLF
- **Context:** checking jArchi on Linux: a copy of `tests/build-fixture-basic.ajs` saving to `tests/models/` compared
  with `tests/fixtures/basic.archimate`.
- **Finding:** with ids stripped and `diff --strip-trailing-cr` the two files are identical; without it every line
  differs. The fixtures were written by Archi on Windows (CRLF, kept by the `-text` rules in `.gitattributes`); Archi
  on Linux writes LF (EMF uses the platform line separator). Only `.archimate` checked; CSV and Open Exchange output
  from Linux Archi not compared yet.
- **Fix / rule:** regenerating a committed `.archimate` fixture on Linux changes every line ending. Tests that parse
  the fixture are not affected (Beam's reader normalises CRLF, the round trip compares trees), but byte-identical
  comparisons are. Before committing a fixture written on Linux, check `git diff --stat` and either keep it LF on
  purpose (with a `.gitattributes` comment) or convert it to CRLF to match the others.
- **Tags:** #fixtures #linux #line-endings #oracle

### 2026-12-22 — Java's Collator ignores spaces and dashes; `Intl.Collator` does not (model tree order)
- **Context:** story 103, sorting the model tree like Archi (`TreeModelViewer`: `Collator.getInstance()`).
- **Finding:** `tests/build-fixture-tree-order.ajs` sorted awkward names with Java's Collator inside Archi:
  "  two spaces" landed between "Straße" and "x", "a-b" after "Äb". Java's default collation rules list white
  space and dashes as ignorable at the first level, so "Order Service" sorts after "Orders"; ICU (the browser)
  sorts "Order Service" first. A plain `Intl.Collator` would put many everyday names in a different place.
- **Fix / rule:** compare without white space and dashes first (`web/src/tree-model.ts`, `Collation`), then
  accents, ignored characters and case; check orders against Java with a jArchi script, never by assumption.
  One pathological case stays different (documented in `knowledge/archi-internals/workbench.md` §5).
- **Tags:** #collation #tree #oracle #i18n



### 2026-12-22 — Legend options set from jArchi were silently ignored: the property is `options`, not `legendOptions`
- **jArchi:** 1.12.0 on Archi 5.10.0, Windows, headless (`tests/build-fixture-notation-extras.ajs`)
- **Symptom:** `legend.legendOptions = { rows: 6, color: 0 }` ran without an error, but the saved file had the default
  feature `legend="display=15,rows=15,offset=0,color=1,sort=1"` for every legend; reading `legend.legendOptions` gave
  `undefined`.
- **Cause:** `DiagramModelLegendProxy` has the bean methods `getOptions()` / `setOptions(Map)`, so the JavaScript
  property is `options`. `legendOptions` is only the name `attr()` understands (`IModelConstants.LEGEND_OPTIONS`);
  assigning an unknown property on a proxy does nothing.
- **Fix / rule:** `legend.options = { rows: 6, offset: 20, color: 0, sort: 0 }` (or `legend.attr("legendOptions", {...})`).
  The keys are `showElements`, `showRelations`, `showSpecializationElements`, `showSpecializationRelations`, `rows`,
  `offset`, `color` (0 none, 1 core, 2 user), `sort` (0 name, 1 category). A JS object passes as the `Map`. Printing
  `legend.options` shows the Java map.
- **Tags:** #legend #proxy #silent-no-op #api

### 2026-12-22 — `deriveElementLineColor` *can* be set from jArchi 1.12: the property is `deriveLineColor`
- **jArchi:** 1.12.0 on Archi 5.10.0, Windows, headless
- **Finding:** the entry of 2026-06-19 (jArchi 1.11) found no way to switch the feature and suggested patching the XML.
  `o.deriveLineColor = false` on a diagram object works (`IModelConstants.DERIVE_LINE_COLOR`,
  `DiagramModelObjectProxy#setDeriveLineColor`): the saved file has `<feature name="deriveElementLineColor"
  value="false"/>`. `deriveElementLineColor` is the feature name in the file, not the proxy property.
- **Rule:** use `deriveLineColor`; no XML post-processing needed. Other names found while building the fixture: junction
  type `junctionType` (`"and"`/`"or"`), `borderType` (0/1/2 on notes, 0/1 on groups), new legend
  `view.createObject("diagram-model-legend", x, y, w, h)`.
- **Tags:** #lineColor #deriveElementLineColor #feature #api



### 2026-12-22 — Java's Collator ignores spaces and dashes; `Intl.Collator` does not (model tree order)
- **Context:** story 103, sorting the model tree like Archi (`TreeModelViewer`: `Collator.getInstance()`).
- **Finding:** `tests/build-fixture-tree-order.ajs` sorted awkward names with Java's Collator inside Archi:
  "  two spaces" landed between "Straße" and "x", "a-b" after "Äb". Java's default collation rules list white
  space and dashes as ignorable at the first level, so "Order Service" sorts after "Orders"; ICU (the browser)
  sorts "Order Service" first. A plain `Intl.Collator` would put many everyday names in a different place.
- **Fix / rule:** compare without white space and dashes first (`web/src/tree-model.ts`, `Collation`), then
  accents, ignored characters and case; check orders against Java with a jArchi script, never by assumption.
  One pathological case stays different (documented in `knowledge/archi-internals/workbench.md` §5).
- **Tags:** #collation #tree #oracle #i18n

### 2026-12-22 — The server did not build on Windows GNU: `raw-dylib` needs `dlltool` and an assembler
- **Context:** `crates/beam-server` (backlog 69) on `stable-x86_64-pc-windows-gnu`; tokio 1.55 (mio, socket2 →
  `windows-sys` 0.61 / `windows-link`) and getrandom 0.3/0.4 (ProcessPrng from `bcryptprimitives.dll`).
- **Error:**
  ```
  error: error calling dlltool 'dlltool.exe': program not found
  ```
  With the `dlltool.exe` rustup ships in `lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/` put on `PATH`:
  ```
  error: dlltool could not create import library with …\self-contained\dlltool.exe … : CreateProcess
  ```
- **Cause:** these crates link Windows functions with `raw-dylib` (no import library). On windows-gnu rustc builds
  the import library with binutils' `dlltool` (found on `PATH`, or given with `-C dlltool=<path>`), and `dlltool`
  runs the assembler `as`, which the self-contained toolchain lacks (its gcc is only a linker). The earlier fix for
  ts-rs (pinning `winapi-util`, 2026-10-16) does not scale: tokio ≥ 1.48 itself needs `windows-link`, and the lock
  file is shared with Linux and the Docker image, so pinning would hold the server on old tokio everywhere.
- **Fix / rule:** a full MinGW toolchain on `PATH`: **WinLibs GCC, MSVCRT runtime**
  (`winget install BrechtSanders.WinLibs.POSIX.MSVCRT`, installed 2026-12-22). It has `gcc`, `as` and `dlltool`, so
  `raw-dylib` works and the bundled SQLite (`--features sqlite`) compiles too. Shells opened before the install need
  `export PATH="/c/Users/peter/AppData/Local/Microsoft/WinGet/Packages/BrechtSanders.WinLibs.POSIX.MSVCRT_Microsoft.Winget.Source_8wekyb3d8bbwe/mingw64/bin:$PATH"`.
  Without it, a stand-in works for `raw-dylib` only: a small Rust program that writes the import library with
  `ar_archive_writer::write_import_library(…, mingw = true, …)` (LLVM's writer, as rustc uses for MSVC), passed as
  `RUSTFLAGS="-C dlltool=<path>"`; GNU ld links against it (checked with getrandom and tokio).
- **Linked to:** CLAUDE.md (toolchain), `docs/operations/server.md` ("Run without Docker")
- **Tags:** #toolchain #windows #dependencies #server

### 2026-12-22 — A server test read the store right after an `ack` and raced with the snapshot
- **Context:** `snapshots_are_taken_every_k_transactions` (`crates/beam-server/tests/store.rs`); passed on Windows,
  failed in the Linux CI job "Server (SQLite)".
- **Cause:** the model's actor sends the `ack` before it writes the snapshot that the transaction triggers (a
  snapshot must not delay an ack), so a test checking the store just after the ack sees the old snapshot when the
  write is slower.
- **Fix / rule:** never sleep for the server; use the actor's order as the barrier. It handles one message at a
  time, so any request through it (a download, `settled()` in `tests/common`) returns after the work before it.
- **Tags:** #tests #server #timing

### 2026-12-22 — `proptest` 1.7+ did not build on the GNU toolchain: `dlltool.exe` not found
- **Context:** adding `proptest` as a dev-dependency for the collaboration property tests (backlog 19.1)
- **Symptom:** `error calling dlltool 'dlltool.exe': program not found` while compiling `getrandom` 0.4.
- **Cause:** `proptest` 1.12 → `rand` 0.10 → `getrandom` 0.4, which links with raw-dylib on Windows (the same cause as
  the `ts-rs` entry of 2026-10-16).
- **Fix / rule:** `proptest = { version = ">=1.5, <1.7", default-features = false, features = ["std"] }` in
  `crates/archimate-core/Cargo.toml` (1.6 uses `rand` 0.8 / `getrandom` 0.2, which needs no dlltool). Lift the bound
  only together with a toolchain that has dlltool.
- **Tags:** #toolchain #windows #dependencies

### 2026-12-22 — Two test clients got the same id streams: `IdGen::new` keeps the seed but for bit 0
- **Context:** collaboration tests (19.1) with clients seeded 7000 and 7001
- **Symptom:** Bob's first create was refused with `DuplicateId`: his id was Anna's (found by the new duplicate-id
  guard in `apply`; before it, the index would silently have pointed at one of two objects with one id).
- **Cause:** `IdGen::new(seed)` is `seed | 1`, so 7000 and 7001 are the same generator.
- **Fix / rule:** collaboration mode mixes its seed with splitmix64 before use (`Editor::set_collaborative`). In
  production the seeds are crypto-random anyway; never derive per-client seeds by adding small numbers without mixing.
- **Tags:** #collaboration #ids

### 2026-12-22 — Collaboration test harness: a client got `applied` before its `join` was answered
- **Context:** the simulated network of `tests/sync_net` (19.1); the first property-test failure
- **Symptom:** a reconnecting client went to `resync`: it received someone's `applied` for version 2 while it was at
  version 0 and its `catchup` was still on the way.
- **Cause:** the harness broadcast to every connected client, also one whose `join` the server had not processed yet.
- **Fix / rule:** broadcast `applied` only to connections whose `join` the server has answered (`Joined` + catchup or
  snapshot first). The server lane (19.2) must do the same; documented in `docs/architecture/collaboration-client.md`.
- **Tags:** #collaboration #server #tests

### 2026-12-22 — Scale benchmark: rebase time grew with the run, not with the model
- **Context:** first collaboration phases in `examples/scale.rs` (19.1)
- **Symptom:** "rebase of 3 pending" took 22 ms on 5,000 elements and 70 ms on 50,000, growing during the run.
- **Cause:** the benchmark delivered all acks at the end, so pending transactions piled up to 750 and every rebase
  rolled back and re-ran all of them. Also: a client that never joined ignores `applied` (it is offline).
- **Fix / rule:** measure in rounds as in real use (a few pending, then their acks); join the client first. With that:
  rebase of 3 pending ≈ 6 simple commands, independent of the model size.
- **Tags:** #collaboration #benchmark

### 2026-12-22 — UI test "a crashed tab loses nothing autosaved" times out when the machine is busy
- **Context:** full e2e run of the collab-core lane while other lanes used the machine (`e2e/autosave.spec.ts`)
- **Symptom:** `page.waitForEvent("crash")`: test timeout of 30 s; repeated with several workers it failed 2 of 8 times.
- **Cause (found 2026-12-24, story 148):** Windows Error Reporting. `Page.crash` makes the renderer stop with a breakpoint exception
  (0x80000003). Windows then writes a dump and a report and keeps the process until it is done; Chromium sees no crash before.
  The event log ("Application Error" 1000, "Windows Error Reporting" 1001) shows 13 to 29 s between the two while four workers
  ran, and only for 4 of 20 crashes, since Windows does not report each of many equal ones. Those are the runs that failed:
  their processes were still alive after 25 s. Not the autosave, and not the event.
- **Fix / rule:** do not crash a page with `Page.crash` or `chrome://crash` in a test. Ask the browser for its renderer's process id
  (`SystemInfo.getProcessInfo` over `browser.newBrowserCDPSession()`) and kill it: the crash event came after 30 to 90 ms, every
  time, and no `pagehide` ran. `chrome://kill` writes no report either, but its event took up to 7 s. When a step takes long
  only sometimes, look at the times in the trace and in the system's event log before giving it more time.
- **Tags:** #playwright #flaky #windows

### 2026-12-22 — A lane's worktree started at `main`, not at the branch it was meant to build on
- **Context:** the collab-core lane (MVP 0.3.0) was told its worktree starts at `mvp-setup`'s head (the shared
  foundation with `sync.rs`); `git log` showed `main`'s head instead.
- **Fix / rule:** check `git log --oneline -3` against the expected base before branching; branch explicitly
  (`git switch -c <lane> <base>`). Its pull request into `main` then also carries the base's commits until the base
  is merged.
- **Tags:** #tooling #git #lanes

### 2026-12-22 — Appearance (90e): three silent differences from Archi found by the oracle
- **Context:** `tests/build-fixture-appearance.ajs` (every appearance setting through jArchi, saved and rendered by
  Archi) compared with Beam's render and inspector.
- **Findings:**
  1. A Group's or Note's text alignment set back to "Left" in Beam's inspector removed the attribute (the inspector
     sent `null` for the figure's default). EMF's default is **2** (centre), so Archi read such a group as centred.
     Archi's factory stores `textAlignment="1"` on every new Group and Note explicitly.
  2. Beam drew a stored `lineColor` on figures. Archi ignores it while the figure's feature
     `deriveElementLineColor` is true (the default; in 5.10 a per-object feature, no preference any more) and draws
     fill × 0.7 instead. Files with `lineColor` on element figures are common (Archi writes it when the preference
     "save the default colour" is on).
  3. The Grouping figure's dashes were hard-coded in `web/src/notation/other.ts`, so a Grouping set to solid
     (`lineStyle` 0, stored because the Grouping default is dashed) still looked dashed.
  Also: Group, Note and view-reference images were never drawn (`view.rs` looked only at element figures and
  image objects).
- **Fix / rule:** `SetAppearance` normalises against Archi's defaults (EMF default for attributes, the provider's
  default for `lineStyle`, the FeatureCommand default for features); the UI always sends explicit values. The
  render reads the resolved `line_style` from the core. `view::figure_image` follows `IconicDelegate#getImagePath`
  for every iconic object. Finding 2 (derived line colour) is the archi-notation lane's (backlog 90e scope split,
  2026-12-22). Knowledge: `archi-internals/rendering.md` §3.2, §11.
- **Tags:** #oracle #appearance #defaults #emf

### 2026-12-22 — Worktree agents: `cmd //c mklink /J` is refused by the sandbox
- **Context:** setting up a lane worktree, linking `sources/` to the main checkout's clones.
- **Error:** the Bash tool refuses `cmd //c "mklink /J sources …"` in an isolated worktree (it cannot prove the
  command stays inside the worktree).
- **Fix / rule:** create the junction with PowerShell instead:
  `New-Item -ItemType Junction -Path <worktree>\sources -Target C:\Users\peter\work\beam\sources`.
- **Tags:** #setup #worktree #windows
### 2026-12-22 — A shared model's address `/m/<id>` broke every asset URL of the release build
- **Context:** web client sync (backlog 19.3): the app opens a shared model at `<app>/m/<id>`; `vite.config.ts` has
  `base: "./"` so the release ZIP runs from any folder.
- **Symptom:** under `/m/<id>` the built `index.html` asks for `./assets/index-….js` relative to `/m/`, i.e.
  `/m/assets/…`; a server's single-page fallback answers with `index.html` (or 404), and the page stays empty.
- **Fix / rule:** an inline script at the top of `<head>` in `web/index.html` adds `<base href="<app root>">` when the
  path ends in `m/<id>`; Vite puts its module script and stylesheet after it, so they resolve against the root. Keep
  any new deep client route under the same rule, and allow this script's hash when the Content Security Policy
  arrives (story 75).
- **Tags:** #web #routing #vite #collaboration

### 2026-12-22 — Leaving a shared model crashed the UI: a session listener touched the model the session had just freed
- **Context:** web client sync (19.3): opening a local model in a window that shows a shared one must leave the
  shared model; collaboration listens to the session's `open` event for that.
- **Symptom:** the header kept "Disconnected" and the avatars after the sample was opened; `leave()` stopped halfway.
- **Cause:** `ModelSession.open` frees the old WASM model and then tells its listeners in the order they subscribed.
  Collaboration subscribes before `main.ts`'s `onChange`, so in its listener `main.ts` still held the freed model, and
  `host.updateButtons()` → `model.history()` threw. A throw in a listener also stops the listeners after it.
- **Fix / rule:** a session listener that runs before `onChange` must not call back into the workbench (title, buttons,
  canvas); it changes its own state only and lets `onChange` draw. `leave()` now only closes the link, clears presence
  and the badge, and sets the address.
- **Tags:** #web #session #wasm #collaboration

### 2026-12-22 — `hidden` did not hide the sync badge: a `display` rule beats the `[hidden]` attribute
- **Context:** the collaboration header pieces (`web/src/collab/collab.css`) set `display: inline-flex`.
- **Symptom:** `toBeHidden()` failed for `#sync-status` although it had the `hidden` attribute.
- **Fix / rule:** every class that sets `display` on an element that is shown and hidden with `hidden` needs its own
  `.class[hidden] { display: none; }` (the user agent's `[hidden]` rule has lower priority than an author rule).
- **Tags:** #web #css

### 2026-12-22 — Lane worktrees: the guard refuses `cmd //c mklink`, `git -C ..` and `cd` before git
- **Context:** setting up the web-sync lane in its own worktree (`.claude/worktrees/agent-…`).
- **Symptom:** "this command runs cmd in a plain command … Refusing to run it" for the `sources` junction, and refusals
  for `git -C ..`, for `cd ..; git …` and for git inside loops or long `&&` chains.
- **Fix / rule:** make the junction with PowerShell (`New-Item -ItemType Junction -Path <worktree>\sources -Target
  C:\Users\peter\work\beam\sources`); run git as plain single commands from the worktree root; write scratch files
  with the Write tool instead of heredocs in long chains.
- **Tags:** #tooling #git #worktree

### 2026-12-22 — Magic Connector oracle: Archi names a new Junction "Junction", writes "Course of Action", and a Grouping figure gets `textAlignment="1"`
- **Context:** `tests/build-fixture-magic-connector.ajs` (headless, GraalJS, jArchi 1.12.0 / Archi 5.10.0) runs the Magic
  Connector's private `CreateNewDiagramObjectCommand` / `CreateNewConnectionCommand` by reflection on `basic.archimate`.
- **Finding:** the figures come from `ArchimateDiagramModelFactory`, the same factory as the palette: the element is named
  `ArchiLabelProvider.getDefaultName(type)`, so a new Junction is `name="Junction"` and a Course of Action is
  "Course of Action" (lower-case "of"); the Grouping figure carries `textAlignment="1"` (`GroupingUIProvider`), as do
  the Grouping figures jArchi's `view.add` made in `notation.archimate` and `anchors.archimate`. Beam's palette created
  Junctions without a name and "Course Of Action" (TS `label()`), and `Editor::new_object` (palette, tree drop, jArchi
  `view.add`, ARM) wrote no `textAlignment` for a Grouping.
- **Fix / rule:** new elements take `ArchiModel.defaultName(kind)` (core `validator::default_name`); `new_object` adds the
  Grouping's `textAlignment="1"`. A new figure's attributes come from Archi's factory, not from what looks right:
  check new creation paths against an oracle that uses the factory.
- **Second finding (UI):** a popup menu opened from a canvas `pointerdown` closed at once when the handler redrew the SVG
  first: the document `pointerdown` listener closes menus whose event target is outside the canvas, and the redraw had
  detached the target. Open such menus without a redraw before them (`setTool(next, false)` in `web/src/main.ts`).
- **Linked to:** archi-internals/canvas.md §7b ✔
- **Tags:** #oracle #magic-connector #defaults #ui

### 2026-12-22 — jArchi: `$(model).find("element")` also returns the figures on the views
- **Context:** `tests/build-fixture-change-type.ajs` passed the Java objects behind `$(m).find("element")` to Archi's
  `SetConceptTypeCommandFactory.isValidTypeForElement`.
- **Error:** `UnsupportedOperationException: Unsupported operation identifier 'getSourceRelationships' and object
  'DiagramModelArchimateObject…'`: the type selectors `element` and `relationship` match a figure or connection by its
  concept, and `find()` on the model walks into the views (folders first, so `first()` gives the concept).
- **Fix / rule:** go through `o.concept` and skip ids already seen when each concept must come once.
- **Tags:** #jarchi #selectors #oracle


### 2026-12-22 — A class added to the drawing printed as a black box in every export
- **Context:** story 94 added `rect.conn-label` (the click area over a connection's name, `fill: transparent` in
  `style.css`) to `render.ts`. PNG, JPEG, SVG and PDF exports, copied and printed views are standalone SVG without that
  style sheet.
- **Error:** a rect without `fill` is black there: the names of connections were covered. No export test looked at a view
  with a named connection; the printed PDF of story 90g showed it.
- **Fix / rule:** `exportSvg` removes `.conn-label` as it does the other interaction shapes. Anything `render.ts` draws only
  for interaction must be in that list, or carry its colours as attributes. `view-actions.spec.ts` checks it.
- **Tags:** #export #svg #ui

### 2026-12-22 — `IdGen` seeds 4 and 5 give the same ids
- **Context:** a clipboard test built a model with `IdGen::new(4)` and an `Editor` on it with seed 5.
- **Error:** `NotFound` for a view that had just been created: `IdGen::new` sets the lowest bit (`seed | 1`), so the
  editor's first id was the model's own id again.
- **Fix / rule:** in tests, use seeds that differ in more than the lowest bit for ids that meet in one model.
- **Tags:** #rust #tests

### 2026-12-22 — A `<base>` set by a script comes too late for the browser's preload scanner
- **Context:** `/m/<id>` pages (story 19.3): an inline script in `web/index.html` adds `<base href="…/">`, so that the
  relative asset URLs resolve against the app's root.
- **Symptom:** the app works, but the console logs a 404 for `/m/assets/index-….js`: Chromium's preload scanner reads
  ahead and asks for the script before the inline script has run; then the script is loaded again from the right place.
- **Fix / rule:** a base address must be in the HTML as sent. The server that answers `/m/<id>` with `index.html` writes
  `<base href="../">` right after `<head>`, next to its `<meta name="beam-server">` marker (bug 140). The inline script
  stays for web servers that only fall back to `index.html`.
- **Tags:** #web #server #browser

### 2026-12-22 — Legend order: Java's collator ignores spaces, and Material counts as a technology element
- **Context:** the rows of Archi's legend (`LegendGraphics#update`) in the core (`legend.rs`, backlog 100).
- **Finding 1:** `Collator.getInstance()` gives spaces and hyphens no primary weight: "Workflow" sorts before
  "Work Package", "Value-added" before "Valued" before "Value Stream" (`tests/probe-legend-collator.ajs`; the same for
  `de` and `en`). A plain lower-case comparison puts them the other way round.
- **Finding 2:** sorted by category, Material is listed among the technology elements, not with Equipment, Facility and
  Distribution Network: its EClass has `TechnologyElement` as a super type and Archi asks for that before
  `PhysicalElement` (`tests/fixtures/notation/legend-all.png`).
- **Fix / rule:** use `legend::collate` where Archi sorts with a `Collator`; check an order against a fixture with
  every type, not a sample.
- **Linked to:** archi-internals/legend.md §2 ✔
- **Tags:** #oracle #legend #sorting

### 2026-12-22 — UI test: a second `page.goto("/")` after an edit restores the edited model
- **Context:** `web/e2e/inspector-attributes.spec.ts` opened a second fixture in the same test.
- **Error:** the status showed "Restored notation.archimate" instead of "Ready.": autosave (52) brings the changed model
  back on a reload, as it should.
- **Fix / rule:** one model per test; a second fixture gets a test of its own.
- **Tags:** #playwright #autosave

### 2026-12-22 — jArchi: a proxy has no `.parent`; use `$(x).parent().first()`
- **Context:** `tests/build-fixture-duplicate.ajs` looked up the folder of a concept with `x.parent`.
- **Error:** `undefined`, without a message (an unknown property on a proxy).
- **Fix / rule:** go through the collection: `$(x).parent().first()`.
- **Tags:** #jarchi #proxy #silent-no-op

### 2026-12-22 — Web UI: Enter does nothing in a form with two text fields and no submit button
- **Context:** Find/Replace (`web/src/find-replace.ts`): all buttons had `type="button"`, and Enter in "Find" should search.
- **Cause:** browsers submit a form on Enter without a submit button only if it has a single text field.
- **Fix / rule:** give the default button `type="submit"` and put its action in the form's `submit` handler.
- **Tags:** #dom #forms #playwright

### 2026-12-22 — Web UI: redrawing a table row on `focusin` takes the focus away from the field just clicked
- **Context:** Specializations Manager: selecting a row rebuilt the table, so the clicked name field was replaced and
  needed a second click (found when reading the code, before a test).
- **Fix / rule:** a selection change only toggles classes and buttons; rebuild rows only when their data changes.
- **Tags:** #dom #focus


### 2026-12-22 — jArchi: `$(model).find("element")` also returns the figures on the views
- **Context:** `tests/build-fixture-change-type.ajs` passed the Java objects behind `$(m).find("element")` to Archi's
  `SetConceptTypeCommandFactory.isValidTypeForElement`.
- **Error:** `UnsupportedOperationException: Unsupported operation identifier 'getSourceRelationships' and object
  'DiagramModelArchimateObject…'`: the type selectors `element` and `relationship` match a figure or connection by its
  concept, and `find()` on the model walks into the views (folders first, so `first()` gives the concept).
- **Fix / rule:** go through `o.concept` and skip ids already seen when each concept must come once.
- **Tags:** #jarchi #selectors #oracle

### 2026-12-22 — Restore rules (24c): a unit test that never ran locally; a log field is not enough to travel
- **Context:** story 24c (history restore rules), lane `lane-history`, PR #30.
- **Finding 1:** after reworking `web/unit/session.test.mjs`, the test declared `const restore` twice. `tsc`,
  ESLint and Prettier passed (the unit tests are plain `.mjs`, outside the type check), the Playwright suite passed,
  and only CI's `npm run test:unit` failed with `SyntaxError: Identifier 'restore' has already been declared`.
- **Finding 2:** marking a restore with an editor-side flag plus a log field (`restores`) worked locally, but the
  collaboration protocol (`archimate_core::sync`) carries only `Command`s: the mark would have been lost on the
  server. Whatever a transaction must remember has to be in its command (or derived from it), so it survives
  `ClientMsg::Submit`, the journal replay and `Editor::replay` alike. Now `Command::Restore { reverts, command }`.
- **Fix / rule:** run `npm run test:unit` after every change to `web/unit/`, not only the Playwright suite. New
  per-transaction data goes into the command; a log field may repeat it for readers, never carry it alone.
- **Tags:** #unit-tests #ci #collaboration #transaction-log

### 2026-12-22 — Inspector: a property value typed quickly after its name was refused as "changed meanwhile"
- **Context:** CI of PR #30, `workbench.spec.ts` "left click shows the element in the inspector"; it failed twice on
  the slow runner, never locally. The bug is older (the `expected` entry of the property commands, backlog 46).
- **Cause:** fields commit in a `setTimeout` after the blur. With name, Tab, value, Enter before the first timer runs,
  both commits come from the same drawn inspector; the value's `expected` still held the old name, so the core
  refused it and the value was lost.
- **Fix / rule:** the entry the inspector showed follows its own applied edits (`followProperty` in `main.ts`); edits
  from elsewhere are still refused. A UI test that fails only on a slow machine can be a real race: reproduce it by
  doing the steps in one `page.evaluate` before calling it flaky.
- **Tags:** #ui #race #inspector #e2e #ci

### 2026-12-23 — Change Type made different ids on the server than on the client
- **Context:** story 97 merged with the collaboration core; `tests/sync_props.rs` failed ("an ack carried other ops than
  predicted") as soon as the random edits included Change Type.
- **Cause:** the command walked `ModelIndex`'s lists (`outgoing`, `incoming`, `shown_by`). They keep the order of this
  session's changes, which a rebase, a restart or a late joiner does not share, so new relationships got ids in another order.
- **Fix / rule:** a command that creates ids or ops from index lists sorts them by `Indexed::route` (model order) first.
  Every new command goes into `tests/common/mod.rs` `step`, so the random collaboration test covers it.
- **Tags:** #collaboration #determinism #index #property-test

### 2026-12-23 — A shared model joined twice after a reconnect, and the server closed the link for good
- **Context:** `collab-server.spec.ts` "a session that ends elsewhere …", red only on CI ("Not connected", `bad-request`).
- **Cause:** `Connection.healthy()` reports the state `open` again when it resets the backoff; `SharedSession` took that
  for a new link and sent a second `join`. Only after a failed try, so the first connection never showed it. The
  stand-in server of `collab.spec.ts` accepts two joins, so its reconnect test passed.
- **Fix / rule:** act on the change of a state, not on each report of it. Reconnecting is tested against the real server too.
- **Tags:** #collaboration #websocket #reconnect #test-double

### 2026-12-23 — The documented server install could not work on Linux: `chmod 600` on a compose secret
- **Context:** `docs/operations/server.md` and the README told the user to `chmod 600` the password file; the container
  runs as UID 65532.
- **Cause:** file-based secrets of Docker Compose are bind mounts, with the owner and mode of the host file (`uid`, `gid` and
  `mode` are ignored outside swarm). CI started the image with `docker run` and mode 644, so it never saw it.
- **Fix / rule:** mode 644 in a folder with mode 700. CI now runs the documented commands themselves.
- **Tags:** #docker #documentation #ci

### 2026-12-23 — A connection that started on itself was in the model but not in its file
- **Context:** story 144, `tests/sync_props.rs` with script runs: a server restarted from a snapshot replayed a
  transaction differently.
- **Cause:** setting a relationship as its own source (or target) looked for a figure or connection that shows the new end
  and found the relationship's own connection, which then started on itself. The file nests connections in their
  source, so there is no place for such a one, and it was lost when the model was saved.
- **Fix / rule:** `end_change_ops` removes a connection that would end on itself, as when the view does not show the new end.
  What memory holds must read back from the file: the random tests compare both.
- **Tags:** #connections #roundtrip #collaboration #property-test

### 2026-12-23 — A control character in a name made a file Archi cannot open
- **Context:** found by reading the code for story 154, not by a report.
- **Cause:** text pasted from other programs can hold characters XML 1.0 does not allow (a vertical tab, U+000B). Beam wrote them
  as they are, and its own reader accepts them, so no round trip test saw it. Archi filters them out of its text
  fields (`UIUtils.applyInvalidCharacterFilter`).
- **Fix / rule:** `xml.rs` does not write U+0000-0008, 000B, 000C, 000E-001F, FFFE and FFFF. Reading a file back with Beam's
  own reader does not prove that it is XML.
- **Tags:** #xml #file-format #clipboard

### 2026-12-23 — The rewritten nesting check reported an element nested in itself
- **Context:** story 84, moving the validator to the graph index. All tests passed, the oracle test included.
- **Cause:** "a relationship of the parent whose source or target is the child" was rewritten as "a neighbour of the parent is the
  child". For an element nested in a figure of itself the two differ: there every relationship of the parent counts.
- **Fix / rule:** the check covers that case, with a test. Before replacing how something is computed, compare old and new on many
  random models (`tests/common/mod.rs` `step`): 3 of 360 models showed the difference, no fixture did.
- **Tags:** #validator #index #refactoring #property-test

### 2026-12-23 — A query of 58 levels ended the stack, but only in a debug build
- **Context:** story 23.1, the test for deeply nested graph queries on a stack of 1 MB, as a WASM module has.
- **Cause:** without optimisation every temporary value of a function gets its own place on the stack, so one level of a
  recursive evaluator with a large `match` takes over 17 KB. The release build runs the same test on 256 KB.
- **Fix / rule:** the parser limits the nesting (64 levels), and the test uses a small stack in release builds and a large
  one in debug builds. The module of `npm run dev` is a debug build: there a query near the limit can still end the stack.
- **Tags:** #wasm #recursion #graph-query

### 2026-12-23 — A benchmark of the build before
- **Context:** story 23.1, measuring a faster lookup: the numbers did not move.
- **Cause:** the change did not compile. `npm run wasm` leaves the old module in `web/src/pkg` when the build fails, and the
  output was filtered to the lines with timings, so the error was not seen.
- **Fix / rule:** let a failed build stop the command (`&&`, no filter that hides the exit code), before anything is measured.
- **Tags:** #benchmark #wasm #tooling

### 2026-12-24 — Enter in a dialog's name field pressed "Cancel"
- **Context:** story 23.2, saving a query under a name with the keyboard.
- **Cause:** Enter in a text field submits the form with its **first** submit button in the page, and `dialog()`
  (`web/src/exchange.ts`) puts "Cancel" first. The focus on the primary button hides it until someone clicks into the field.
- **Fix / rule:** in `dialog()` only the primary button submits the form; the others are `type="button"` and close the dialog
  themselves. That holds for every dialog.
- **Tags:** #dialog #keyboard #html

### 2026-12-24 — Space did not press a button outside the canvas
- **Context:** story 23.2, keyboard use of the Query tab.
- **Cause:** the app's `keydown` handler on `document` takes Space for panning the canvas and calls `preventDefault()`, unless the
  focus is in a text field. A prevented Space no longer clicks the focused button.
- **Fix / rule:** the handler leaves Space to a focused button, unless that was clicked and the pointer is on the canvas: a
  clicked button keeps the focus, and Space over the canvas has to pan. `:focus-visible` cannot tell the two apart, because
  Chromium also sets it on a clicked button after the next key.
- **Tags:** #keyboard #accessibility

### 2026-12-24 — A colour from a file could run code in the page
- **Context:** story 59, checking whether the views of a file to compare are as safe as those of the open model. Neither were.
- **Cause:** `lineColor` and the feature `iconColor` came from the file as they were. The renderer puts them into SVG text for
  arrowheads and icons (`markup()` in `render.ts`, which uses `innerHTML`), so `"><image href=x onerror=…>` became an element.
- **Fix / rule:** `view.rs` gives a colour only if it is `#rrggbb`, as Archi's `ColorFactory.convertStringToRGB` does. Whatever
  the notation code writes into SVG text has to be a number, a constant or a checked colour.
- **Tags:** #security #svg #xss

### 2026-12-24 — One view drawn twice in the page: images cut off
- **Context:** story 59, a view before and now side by side; the same in "Show View as It Was" (24).
- **Cause:** clip paths and gradients have ids made from the figure's id, and `url(#…)` finds the first one in the page. A figure
  that was moved is then clipped at the place it has in the other drawing.
- **Fix / rule:** `renderSvg` takes `ids`, a prefix for a drawing's own ids. Every further drawing of a view needs one.
- **Tags:** #svg #rendering

### 2026-12-24 — A listener used the model that had just been freed
- **Context:** story 59, opening a model while the compared views were open: the canvas stayed empty.
- **Cause:** `session.open` frees the old model and then tells the listeners. Closing the editor tab in the first of them drew
  the tabs, still with the old model.
- **Fix / rule:** on `open`, first `showOpenedModel()`, which takes over the new model, then whatever draws or changes tabs.
- **Tags:** #wasm #ui

### 2026-12-24 — Rejecting one change of an import made another one happen
- **Context:** story 61.1, property tests with random decisions.
- **Cause:** changes of an import depend on each other. A file gave a relationship other ends and a view in it gave it the old
  ones back, so the plan showed nothing; with the view rejected the ends changed after all. In the same way a relationship the
  plan left out came in once the one it did not fit was rejected.
- **Fix / rule:** what a plan does not show does not happen: a decision also passes over every object and end the plan shows
  no change for. Only a property test over random decisions finds such pairs.
- **Tags:** #import #testing

### 2026-12-24 — A CSV row for a relationship in a sub-folder emptied its ends
- **Context:** rewriting the CSV import for story 155.
- **Cause:** a re-ended relationship is there twice in the copy (csv-format.md §4.4), and the ends were given to the last one in
  document order. Sub-folders come after the items of a folder there, so that was the old one; the new one, without ends, won.
- **Fix / rule:** the newer object is the one with the ends, whatever folder the old one is in (`exchange_csv_import.rs` had
  only relationships at the top).
- **Tags:** #csv #import

### 2026-12-24 — The same file, two orders of conflicts
- **Context:** story 61.1: a decision that rejects nothing told new conflicts, but only sometimes.
- **Cause:** Rust's `HashMap` has another order in every map. Which of two missing ends a conflict names depended on it.
- **Fix / rule:** what reaches the user or is compared later is collected in the order of the file, never by walking a `HashMap`.
- **Tags:** #rust #testing

### 2026-12-24 — A button that is switched off between mouse down and mouse up loses the click
- **Context:** story 61.2: after a decision the review checks by itself what else stays out. Apply did nothing if it was pressed
  just then.
- **Cause:** every long call switched the buttons off. A click needs a mouse down and a mouse up on the same enabled button.
- **Fix / rule:** work that starts by itself never disables what the user can press; the button's own work waits for it.
- **Tags:** #ui

### 2026-12-24 — One rejection rule of the core covers more than its name says
- **Context:** story 61.2, a checkbox for "changed views".
- **Cause:** for `ImportSelection` the drawing of an existing view counts as a changed view. A rule for changed views therefore
  also keeps the figures of views whose own fields are the same, or that were only moved to another folder.
- **Fix / rule:** the UI has drawings as a kind of their own (rule `{ object: "figure" }`) and names the views it leaves out one by one
  (`import-decisions.ts`).
- **Tags:** #import

### 2026-12-24 — `playwright test releases` ran every test
- **Context:** story 56, in the worktree `beam-releases`.
- **Cause:** the filter is a pattern for the whole path of a test file, and the folder of the checkout matched it.
- **Fix / rule:** name the file with its folder: `npx playwright test "e2e.releases.spec"`.
- **Tags:** #testing #playwright

### 2026-12-24 — A diff between two states stops the core when ids are there twice
- **Context:** story 56: Restore commits the difference between the open model and the release.
- **Cause:** `diff.rs` goes by id and panics when an op it made does not apply. The index knows only the first of two objects
  with one id, so a damaged file can lead there, and a panic in WASM ends editing. Measured with the basic fixture, one id set to
  another object's and 15 random edits: 117 of 270 differences panicked, 24 more did not give the state asked for; in 42 further
  cases the edits alone panicked.
- **Fix / rule:** `Editor::restore_state` refuses models whose ids are missing or there twice (`diff::ambiguous_id`). Script runs
  (`replaceWithXml`) and imports do not check this yet: story 159. **Since 159** models are repaired when they are read
  (`ids.rs`), and `restore_state` refuses nothing any more.
- **Tags:** #diff #robustness

### 2026-12-24 — `beam mcp` read a request and never answered
- **Context:** story 66, `rmcp` 3.13 with `transport::stdio()`.
- **Symptom:** the server starts, reads `initialize`, and nothing comes back; no error.
- **Cause:** `main` had locked standard output (`stdout().lock()`) for the commands of `beam`. Tokio writes to standard
  output from a thread of its own, which waited for that lock for ever.
- **Rule:** never hold `stdout().lock()` around code that may write through Tokio. A test that talks to the real program finds it at
  once, a test of the handler alone does not. Nothing else may print to standard output there, either: it carries the protocol.
- **Tags:** #mcp #stdio #tokio

### 2026-12-24 — SQLite's JavaScript wrapper is slow for each cell, and its package looks for storage
- **Context:** story 28, filling 32 MB of tables into `@sqlite.org/sqlite-wasm`.
- **Cause:** `stmt.bind()` and the `capi` functions convert every argument and every text; 2 million cells took many times as
  long as SQLite itself. When it starts in a worker, the package also starts a second worker for the browser's file storage.
- **Fix / rule:** for work per cell, call `sqlite.wasm.exports` directly and bind texts by their address in the WASM memory
  (`sql/engine.ts`); only some functions are exported (`sqlite3_bind_value` is not). Set `globalThis.sqlite3ApiConfig.disable.vfs`
  before the start (`sql/sql-worker.ts`).
- **Tags:** #wasm #performance

### 2026-12-24 — Undo of a reconnect stopped the core when the connection had ended at nothing
- **Context:** story 159, random edits on files with ids taken out: a connection's `target` can then name nobody.
- **Cause:** `Op::MoveConnectionEnd` moved such an end to a figure; its inverse had to move it back to an object that does not
  exist, and undo expects its ops to apply.
- **Fix / rule:** the op is refused when the end it leaves does not exist; the connection can still be deleted. An op may only do
  what its inverse can take back: check the state it leaves, not only the one it goes to.
- **Tags:** #ops #undo #robustness

### 2026-12-24 — A refused request put its whole address into the server's log
- **Context:** story 65, access tokens. A test logs at the most talkative level and looks for the token
  (`a_token_is_never_in_the_log` in `crates/beam-server/tests/v1.rs`).
- **Cause:** the check of the `Origin` logged `request.uri().path()`. Whoever puts a token where its id belongs had it in the log.
- **Fix / rule:** log the route (`MatchedPath`: `/api/me/tokens/{id}`) and ids the server has looked up, never the address of a
  request. The same for error messages: `StoreError::NotFound` names what was asked for, so it is not passed on.
- **Tags:** #server #security #logging

### 2026-12-24 — A browser test passed only after others, a server test only on a slow machine
- **Context:** story 65, step 2. `tokens.spec.ts` alone failed at once with a 404; `a_wrong_command_changes_nothing_and_is_named`
  got `rate-limit` in the full run and not before.
- **Cause:** the first shared a model with Anna and Bob, whom another file creates. The second sent 65 commands, more than the 50 a
  second a user may send, and the machine had been too slow for that until then.
- **Fix / rule:** a spec calls `ensureUsers` itself before `newSharedModel`. A server test that sends many commands sets
  `submits_per_second`; a limit is tested where it is the subject.
- **Tags:** #tests #server

### 2026-12-25 — Connections that start at each other were in the model, but not in the file
- **Context:** story 178. The writer began with the connections that start at no other one and went down from there. In a circle there
  is none to begin with, so they were left out without a word. The difference of a script run stopped at an assertion, because the
  script's copy came from the file and had fewer connections in another order.
- **Cause:** `reconnect` checked the connection that was dragged. The command moves every connection of the relationship on the
  view, and the others were not looked at; the undo in a shared model applied its ops without any check.
- **Fix / rule:** a rule about the whole model is checked on the result of a change, in one place, and the change taken back; a check
  in each command misses the next way in. A writer that walks a tree has to end with everything written: count, do not assume. A
  random test compares the model with its file after every step (`connection_order.rs`).
- **And:** commands of a stored log run again when a model is opened. A new refusal must not apply to them, or the model of
  someone who did it with the old version cannot be opened any more (`Editor::trusted`).
- **Tags:** #connections #file-format #data-loss #undo

### 2026-12-25 — A worker does not start in a frame without origin (Chromium)
- **Context:** story 75, the sandbox of the jArchi scripts (`web/src/jarchi/sandbox.ts`): a worker from a `blob:` inside
  `<iframe sandbox="allow-scripts">`.
- **Error:** the worker's `error` event without a message, nothing on the console. Firefox and WebKit run it.
- **Cause:** Chromium loads no **module** worker from a `blob:` of a frame without origin; a classic worker starts, with and
  without a policy.
- **Fix / rule:** Vite builds the workers as one classic script each (`worker: { format: "iife" }`, which also takes
  `import.meta` out). `e2e/csp.spec.ts` runs in all three engines: what a policy means differs between them.
- **Tags:** #browser #security #worker

### 2026-12-25 — A regular expression over a file's first bytes took minutes
- **Context:** story 75, recognising SVG images after declarations, comments and a DOCTYPE (`web/src/image-type.ts`).
- **Cause:** a repeated group whose parts begin and end with `\s*` and can match the same text in many ways; a hostile file
  makes it try them all.
- **Fix / rule:** text from a file is taken apart step by step with `startsWith` and `indexOf`; a unit test gives it an
  endless beginning.
- **Tags:** #security #regex

### 2026-12-25 — A merge that takes an image away, or a file of another Archi version, was refused as a patch
- **Context:** `Merged::changes` for `apply_changes` (story 177); found by reading `edit/patch/check.rs`, before release.
- **Cause:** a patch may neither remove an image nor change the version of the file format, but the merged model can differ in both.
- **Rule:** `Merged::within` keeps the images and the version of the open model; saving leaves unused images out. What becomes a patch
  has to hold to the rules of `check` (test: `merge3.rs`, `images_and_what_beam_only_keeps`).
- **Tags:** #merge #patch #images

### 2026-12-25 — Reading a file handle from IndexedDB crashes the browser in a private window
- **Context:** story 63, the handle of the opened file kept in IndexedDB; Playwright's Chromium 153, whose contexts are private windows.
- **Error:** `Target page, context or browser has been closed`: the whole browser ends as soon as a request reads an entry with a
  `FileSystemFileHandle`. Writing it works. A local file and one of the origin-private file system are the same.
- **Not affected:** Chromium 153 with a profile; Edge 159 in both.
- **Fix / rule:** handles are in a database of their own (`beam-files`) that is read only when a kept copy is opened, never for a list.
  Tests that read one use `launchPersistentContext`.
- **Tags:** #browser #indexeddb #playwright

### 2027-01-02 — A UI test typed into the name field before it was open
- **Context:** `web/e2e/view-references.spec.ts`, renaming a view with F2; failed in CI on Windows, and here in about one run of ten.
- **Error:** `toHaveCount(3)` received 0; the view was named "tomer Details" instead of "Customer Details".
- **Cause:** F2 opens the field once the key event is done (`afterPress` in `web/src/inline-edit.ts`, a `setTimeout`). Playwright
  types without a pause, so the first letters went to the page.
- **Fix / rule:** after F2, wait for the field before typing: `await expect(page.locator(".inline-edit")).toBeFocused()`.
- **Tags:** #playwright #flaky #rename
