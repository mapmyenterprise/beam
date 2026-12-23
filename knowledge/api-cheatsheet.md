# jArchi API – Cheatsheet

Kompakte, wachsende Referenz. Volle Doku: https://github.com/archimatetool/archi-scripting-plugin/wiki
Engine-/Headless-Eigenheiten → [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md), [headless-cli.md](headless-cli.md).

## Selektoren `$(...)`
```js
$("element")                 // alle Elemente
$("relationship")            // alle Relationen
$("business-actor")          // nach Typ
$(".Kundenname")             // nach Name
$("#id-1234")                // nach ID
$("folder")                  // Ordner
$(selection)                 // aktuelle Selektion (GUI; headless leer)
$("view")                    // alle Views
```
Verkettung/Navigation:
```js
$("business-actor").children()
$(element).outRels()         // ausgehende Relationen
$(element).inRels()          // eingehende Relationen
$(element).rels()            // alle Relationen
$(element).objectRefs()      // Diagramm-Referenzen
```

## Collection-Methoden
```js
coll.size()
coll.first()
coll.each(function(o){ ... })
coll.filter(function(o){ return o.name.startsWith("X"); })
coll.filter("business-actor")
coll.add(otherColl)
coll.delete()                // löscht Modell-Objekte – Vorsicht!
coll.clone()
coll.attr("name")            // Bulk-Getter
```

## Element / Relation / View
```js
o.id            o.type            o.name = "neu"
o.documentation = "..."
o.prop("key")               o.prop("key","val")     o.removeProp("key")
o.prop()                    // Array der Property-Keys

model.createElement("application-component", "App")
model.createRelationship("serving-relationship", "", src, tgt)
model.createArchimateView("Name")
view.add(element, x, y, w, h)
view.createObject("group", x, y, w, h)
diagramObject.fillColor = "#ffcc00"
```

## Modell / IO
```js
model.name
model.save()                         // GUI: aktuelles Modell
$.model.load("C:\\pfad\\m.archimate") // Modell laden
model.setAsCurrent?                   // (Version prüfen)
```

## Konsole / Dialoge
```js
console.log("…"); console.error("…"); console.clear();
console.show(); console.hide();      // GUI no-op headless
window.alert("…");                   // GUI-only – headless meiden!
var s = window.prompt("Frage","default");  // GUI-only
```

## Java-Interop (statt npm)
```js
var Files = Java.type("java.nio.file.Files");
var Paths = Java.type("java.nio.file.Paths");
Files.writeString(Paths.get("out.txt"), "hallo");
```

> Einträge mit „(Version prüfen)" gegen jArchi 1.11.0 verifizieren und dann härten.

---

## ✅ BESTÄTIGT aus 30 Produktionsskripten (2026-06-16)

### Collections — weitere Methoden
```js
coll.size()            coll.length          // beide funktionieren (length = array-like)
coll.first()           selection.first()    // .first() existiert auch direkt auf selection
coll.get(i)            // rohes Objekt an Index i
coll.not(otherColl)    coll.not("relationship")   // Ausschluss
coll.is("element")     // Typtest -> bool
coll.isEmpty()         // bool
coll.add(concept)      // hängt an, liefert aber `true` (ArrayList.add), NICHT die Collection; keine Dedup (Oracle 2026-10-14)
coll.find()            coll.find("concept") / .find("element") / .find("relationship")
$("#null")             // leere Collection (Trick zum Sammeln)
$("#" + id)            // Selektion per ID
$("concept")           // ALLE Concepts (Elemente + Relationen)
```

### Ordner (`FolderProxy`) & Modellknoten — verifiziert headless 1.11.0 / GraalJS (2026-09-15)
```js
$("folder")                    // ALLE Ordner, auch verschachtelte Unterordner
$(folder).children()           // direkte Kinder: Concepts UND Unterordner (type === "folder")
folder.createFolder("Name")    // Unterordner anlegen  (model.createFolder existiert NICHT!)
folder.add(concept)            // Concept in diesen Ordner VERSCHIEBEN
folder.concept                 // undefined -> Ordner ist kein Concept
model.type                     // "archimate-model"
$(model).first().id === model.id   // true -> beide Wege erkennen den Modellknoten
```
> ⚠️ Für „alle Concepts eines Ordners" **`$(folder).children()` rekursiv** benutzen, NICHT
> `$(folder).find("element")`: `find()` liefert auch **Diagramm-Objekte** und zieht damit Concepts
> aus Views mit hinein, die gar nicht in diesem Ordner liegen (vgl. Hinweis bei `$(m).find(...)`).
> Muster: patterns.md „Selektions-Scope auflösen".

### Element / Relation
```js
el.specialization              // lesen; setzen mit String ODER null (leeren = null!)
el.prop()                      // Array aller Property-Keys
el.prop(key) / el.prop(key,String(val)) / el.removeProp(key)
// prop(k,v) aktualisiert JEDEN vorhandenen Key k; Duplikat anhaengen: el.prop(k, v, true)
// alle Werte eines Keys: el.prop(k, true) -> Liste. Leerer Key "" geht (nur null wird ignoriert).
// Leere Strings (Key, Value, name, documentation, purpose) schreibt Archi NICHT ins XML
// (EMF-Default ""), verifiziert 1.12.0 headless, tests/build-fixture-properties.ajs
rel.source  rel.target         // lesbar UND setzbar
rel.type = "association-relationship"   // Typ setzbar (Vorsicht: Zwischenzustände invalide)
$(el).rels() / .outRels(type) / .inRels(type)   // Beziehungen
$(el).objectRefs()             // alle visuellen Vorkommen über ALLE Views
$(el).viewRefs()               // Views, die das Concept enthalten
```

### Views & Diagramm-Objekte
```js
var v   = model.createArchimateView(name);
var dо  = v.add(element, x, y, w, h);       // Element platzieren -> Diagramm-Objekt
v.add(relationship, sourceDO, targetDO);    // Verbindung zwischen zwei Diagramm-Objekten
parentDO.add(element, x, y, w, h);           // NESTING: Kind IN Parent (Koords relativ!) – VERIFIZIERT
// ACHTUNG: parentDO.children() existiert NICHT auf dem Diagramm-Objekt-Proxy (Unknown identifier).
dо.fillColor = "#ffcc00";
dо.fontSize *= 2;
var b = dо.bounds; b.x*=2; b.y*=2; b.width*=2; dо.bounds = b;   // bounds = Snapshot, neu zuweisen!
// bounds ist eine Java-Map: b.x geht, JSON.stringify(b) == "{}" und Object.keys(b) = Java-Methoden (Oracle 2026-10-14, error-log)
// Farb-Getter liefern nie null: unset fillColor -> Default (z. B. "#ffffb5"); fillColor = null setzt zurück
dо.deleteAllBendpoints();
dо.relativeBendpoints;                       // [{startX,startY,endX,endY}, ...]
dо.addRelativeBendpoint({startX,startY,endX,endY}, index);
v.viewpoint                                  // Java-Map {id, name}; ohne Viewpoint id "" name "None"; JSON.stringify -> "{}"
v.viewpoint = "layered"                      // per id; unbekannte id -> still "None" (keine Exception) -> id zurücklesen
$(".Main View").attr("viewpoint", "technology")  // attr-Form auf Collection; .attr("viewpoint").id liest
v.isAllowedConceptForViewpoint("location")   // bool; unbekannter Typname -> false (tests/jarchi-oracle/viewpoint.ajs)
connection.concept                           // View-Connection -> Modell-Relation
connection.source.concept / connection.target.concept
v.add(rel, srcDO, otherConnection)           // end on a connection (association to a relationship): the
                                             // connection proxy is a valid end, bendpoints via addRelativeBendpoint
$(view).find("relationship")                 // visuelle Verbindungen in Views
```

### Modell-Validierung / Low-Level
```js
$.model.isAllowedRelationship(type, sourceType, targetType)   // ArchiMate-Regelcheck -> bool
// ⚠️ FALSCH (1.11.0 verifiziert 2026-06-19): model.getArchiRepository() existiert NICHT
//    ("Unknown identifier"). Ebenso NICHT exponiert: ref.getEObject(), ref.getModelObject().
//    Direkt aufrufbar ist getEObject() nicht (protected). KORREKTUR 2026-10-14 (1.12.0/GraalJS, headless):
//    per Reflection geht es doch -> patterns.md "EMF-Objekt hinter einem Proxy":
//      var gm = Java.type("com.archimatetool.script.dom.model.EObjectProxy").class.getDeclaredMethod("getEObject");
//      gm.setAccessible(true); var eo = gm.invoke(proxy);   // Änderungen am EObject: ohne Undo/CommandStack
$(eObject).get(0)                            // EMF-EObject zurück in jArchi-Objekt wrappen
concept.merge(otherConcept)                  // zwei Concepts zusammenführen
```

### Modell erzeugen / speichern
```js
var m = $.model.create("Name");              // neues, leeres Modell (headless ohne --loadModel)
m.createSpecialization("My-Application", "application-component");  // ZUERST anlegen …
var e = m.createElement("application-component", "CRM");
e.specialization = "My-Application";         // … DANN zuweisen (sonst "doesn't exist. Create it first")
m.createRelationship(type, name, src, tgt);
$(m).find("element") / $(m).find("relationship")   // (zählt mit View auch Diagramm-Objekte mit!)
// gilt auch fuer Typ-Selektoren: $(m).find("business-actor") liefert Concept + Diagramm-Objekte.
// Eindeutig: o.concept (bei einem Concept = es selbst) nehmen und nach id deduplizieren.
m.save("C:\\pfad\\modell.archimate");        // (in tests/.. via __DIR__ + "/models/..")
```
> ⚠️ **Die Proxy-API erzwingt ArchiMate-Validität.** `createRelationship(...)` UND der
> `rel.type`-Setter werfen `ArchiScriptException` bei ungültigen Kombinationen. `proxy.getEObject()`
> ist nicht direkt aufrufbar (Reflection-Umweg: patterns.md). → Ungültige Relationen gibt es nur via Import; für Fixtures per
> XML-Postprocessing injizieren. Composition-Self-Loops/Zyklen sind valide → normal erzeugbar.

### jArchi-Dateisystem (`$.fs`) — bestätigt vorhanden
```js
$.fs.writeFile(path, stringContent[, encoding])   // dom/jarchi/FS.java l.26/37
// Es gibt KEIN $.fs.deleteFile in jArchi 1.12.0 (frühere Notiz war falsch).
```

### Style-/Appearance-Properties auf Diagramm-Objekten — ALLE persistieren (1.11.0 / GraalJS, 2026-06-19)
**Save→Reload-verifiziert** (nicht nur Read-Back!) — entspricht 1:1 dem Archi „Appearance"-Tab.
Read-Back allein ist trügerisch (Proxy-Schatten); Beweis nur per Speichern + Neuladen (siehe error-log 2026-06-19).
**Nur über `$(concept).objectRefs()` oder `$(selection)` setzen** — über `$(view).find("element")` ist alles
außer `fillColor` ein stilles No-Op (siehe error-log 2026-06-16).
Styling ist **pro Diagramm-Objekt (pro View)** — für „überall gleich" über alle `objectRefs()` iterieren.
```js
ref.fillColor      = "#rrggbb";   // Fill Colour
ref.opacity        = 0..255;      // Fill Opacity
ref.lineColor      = "#rrggbb";   // Line Colour
ref.lineWidth      = 1|2|3;       // Normal|Medium|Heavy
ref.outlineOpacity = 0..255;      // Line Opacity
ref.lineStyle      = 0|1|2;       // solid|dashed|dotted
ref.iconColor      = "#rrggbb";   // Icon Colour (leer = Default)
ref.textAlignment  = 1|2|4;       // links|zentriert|rechts
ref.textPosition   = 0|1|2;       // oben|mitte|unten
ref.fontSize       = 12;          // Zahl
ref.fontName       = "Arial";
ref.fontStyle      = "normal"|"bold"|"italic"|"bold italic";
ref.fontColor      = "#rrggbb";   // Font Colour
ref.gradient       = -1|0|1|2|3;  // None | Richtungen
ref.figureType     = 0|1;         // Figure-Tab: alternative Notation
ref.labelExpression= "${name}";   // Label-Tab; also on notes, groups, view refs, connections, folders.
                                  // Concepts and Junction figures throw "Label expressions are not supported for ...";
                                  // "" removes the feature; ref.labelValue = Archi's rendered text
                                  // (knowledge/archi-internals/labels.md, error-log 2026-10-15)
conn.labelVisible  = false;       // connection label hidden (feature nameVisible=false); labelValue still rendered
ref.imagePosition  = 0..;         // Image-Tab (imageSource = Bild im Image-Store, separat)
ref.deriveLineColor = false;      // 1.12.0: feature deriveElementLineColor=false, so lineColor is used
                                  // (default true: line colour derived from the fill; error-log 2026-12-22)
note.borderType    = 0|1|2;       // note: dog ear | rectangle | none; group: 0 tabbed | 1 rectangle
junction.junctionType = "or";     // the element (not the figure): "and" | "or"
var legend = view.createObject("diagram-model-legend", x, y, 210, 320);  // Archi 5.10 legend (a note)
legend.options = { rows: 6, offset: 20, color: 0, sort: 0,       // NOT legendOptions (silent no-op)
                   showElements: true, showRelations: true,     // error-log 2026-12-22
                   showSpecializationElements: true, showSpecializationRelations: true };
```

### Bilder und Specialization-Bilder (1.12.0 / GraalJS, headless, Save→Reload verifiziert 2026-10-14)
Quelle: `dom/model/ArchimateModelProxy.java`, `ModelFactory.java`, `DiagramModelObjectProxy.java`.
Beispiel: `tests/build-fixture-specializations.ajs`.
```js
var img = m.createImage("C:\\pfad\\bild.png");   // Java-Map {path, width, height}; path = "images/_<uuid>.png"
                                                 // gleiche Bytes -> gleicher path (dedupliziert)
var p = m.createSpecialization("Gateway", "application-component", img); // 3. Arg optional; nur Elemente
                                                 // (keine Relationen/Junction) dürfen ein Bild haben
p.name / p.type / p.image                        // ProfileProxy; image = Map oder null
dmo.image = img;          // eigenes Bild des Diagramm-Objekts (path muss im Modell geladen sein)
dmo.imageSource = 1;      // 0 = PROFILE (Default), 1 = CUSTOM; nur ArchiMate-Diagramm-Objekte
dmo.imagePosition = 8;    // 0..8 = TOP_LEFT..BOTTOM_RIGHT, 9 = FILL; Default 2; außerhalb -> 0
dmo.showIcon              // Feature iconVisible: 0 if-no-image (Default), 1 always, 2 never
$.model.renderViewToFile(view, "x.png", "PNG", {scale: 1, margin: 10});
```
- Mit `imageSource` 0 zeigt die Figur das Bild der **ersten** Specialization; `dmo.image` bleibt davon
  unberührt (Getter liefert das eigene Bild, oft `null`).
- Getter auf Objekten ohne Feature liefern `-1` (`imageSource`, `imagePosition`) bzw. `null` (`image`).
- **`view.createObject("diagram-model-image", …)` gibt es nicht** — `createObject` kennt nur
  `diagram-model-note`/`note`, `diagram-model-legend`, `diagram-model-group`/`group`, sonst
  `ArchiScriptException: Unsupported type`. Umweg über Archis Palette-Factory + Reflection:
  patterns.md „EMF-Objekt hinter einem Proxy".
- **`renderViewToFile` skaliert zusätzlich mit dem Display-Zoom** (Pref `scaleImageExport`, Default an
  auf Windows/Mac): bei 150 % Windows-Skalierung liefert `scale: 1` 1,5-fache Pixel. Für echte 100 %
  die Pref nur für den Render ausschalten und danach zurücksetzen (error-log 2026-10-14).
- Even with `scaleImageExport` off, draw2d lays the figures out in display-zoom-scaled space, so anchors are
  rounded at HiDPI (1 px). For pixel-exact renders/geometry set the system property `draw2d.enableAutoscale=false`
  as the script's first statement (patterns.md "Archi's computed geometry", error-log 2026-10-14 "Connection-to-connection").

### Konnektoren (Diagramm-Verbindungen) stylen — Teilmenge!
```js
$(rel).objectRefs().each(function(c){
  c.lineColor = "#5a5a58";   // ✅ persistiert
  c.lineWidth = 1|2|3;       // ✅ persistiert
  c.lineStyle = 0|1|2;       // ❌ STILLER NO-OP (liest undefined) — siehe error-log 2026-08-31
});
```
Strichart der Konnektoren nur via XML-Postprocessing: `<feature name="lineStyle" value="0|1|2"/>`
in den `<sourceConnection>` (Archi behält es beim Re-Save). `model.getPath()` / `model.path`
liefern den Modellpfad auch **headless** → Postprocessing direkt aus dem Skript möglich.

### View-Objekt-Typnamen (variieren je nach Archi-Version!)
`"archimate-diagram-model"` (häufigster), `"diagram-model"`, `"canvas-model"`.

### Relationship-Specialization: NUR `.specialization` (amerikanisch), nicht `.specialisation`
**Bestätigt (jArchi 1.11.0, GraalJS, Save→Reload-verifiziert, 2026-09-04):** Anders als bei
Elementen — wo `el.specialisation` (britisch) UND `el.specialization` (amerikanisch) beide als
funktionierende Alias-Getter/Setter existieren — unterstützen **Relationship-Objekte NUR
`.specialization`** (amerikanisch). `rel.specialisation` (britisch) liefert `undefined`.
```js
model.createSpecialization("Owner", "serving-relationship"); // ZUERST anlegen …
var rel = model.createRelationship("serving-relationship", "…", src, tgt);
rel.specialization = "Owner";  // … DANN zuweisen (sonst „doesn't exist. Create it first")
```
Reihenfolge/Fallstrick identisch zu Element-Specializations (siehe „Modell erzeugen / speichern"
unten): erst `createSpecialization(name, typeKebab)`, dann zuweisen. Übersteht Speichern + Neuladen
in frischem Prozess (kein Read-Back-Artefakt). Siehe error-log 2026-09-04.

### `model.createSpecialization(name, type)` ist NICHT idempotent — zwingend try/catch
**Bestätigt (jArchi 1.11.0, GraalJS, 2026-09-04):** Ein zweiter Aufruf mit demselben
`name`+`type`-Paar wirft `ArchiScriptException: "The specialization '…' already exists for
concept type '…'"` — sowohl beim ersten Aufruf, wenn die Specialization schon (z. B. nativ im
geladenen Modell) existiert, als auch bei jedem weiteren Aufruf danach.
**Correction (2026-10-19, jArchi 1.12.0, error-log 2026-10-19):** existence *can* be checked:
`model.specializations` lists the model's specializations (`ProfileProxy`: `name`, `type`, `image` = `{path, width, height}` or `null`;
no `id`; verified headless), and `model.findSpecialization(name, kebabType)` returns one or `null`
(`dom/model/ArchimateModelProxy.java`; from the source, not run yet). The try/catch rule below still holds
for code that does not check first.
**Regel:** `createSpecialization(...)` bei dynamischer/wiederholter Nutzung (z. B. bei jeder
Element-/Relationship-Neuanlage in einer Import-Schleife) IMMER in `try { } catch (e) { /* existiert
schon, Normalfall */ }` einpacken — nie ungeschützt aufrufen, sonst Skriptabbruch beim zweiten
Treffer. Gilt identisch für Element- UND Relationship-Specializations.

### Java-Interop (real genutzt)
```js
var File = Java.type('java.io.File'); new File(p).mkdirs();
java.lang.System.getProperty("user.home" | "java.io.tmpdir" | "user.name")  // java.* direkt
var s = new java.lang.String(bytes, StandardCharsets.UTF_8); s = String(s);  // -> JS-String!
Java.type('java.lang.ProcessBuilder') + java.util.Scanner   // externe Prozesse (PowerShell)
// GUI-Datei­dialog headless NICHT nutzbar:
Java.type('org.eclipse.swt.widgets.FileDialog'); Display.getCurrent().getActiveShell();
```

### Element-Specialization: natives Attribut ≠ Property — und `el[propKey]` funktioniert nie
**Bestätigt (jArchi 1.11.0, GraalJS, 2026-09-04).** Auf **Elementen** funktionieren beide
Schreibweisen als Alias (`el.specialization` und `el.specialisation`) — anders als auf
Relationships, wo nur die amerikanische greift (s. o.). Davon zu unterscheiden ist eine
gleichnamige **Property** wie `Info.Specialization`, die viele gewachsene Modelle
zusätzlich pflegen: das sind zwei komplett getrennte Speicherorte.
```js
el.specialization                                  // natives ArchiMate-Attribut
el.prop("Info.Specialization")                     // Property — voellig unabhaengig davon
el["Info.Specialization"]                          // IMMER undefined: Property-Key ist kein JS-Attribut
```
Die dritte Zeile ist die eigentliche Falle: Code der Form `element[field.propertyKey]` (etwa hinter
einem `isCoreAttribute`-Flag) liest **nie** etwas Sinnvolles, schlägt aber auch nicht fehl — er
liefert still `undefined`. Wer Specializations schreibt, muss das Attribut explizit ansprechen und
eine ggf. vorhandene Property separat synchron halten. Reihenfolge/Fallstricke wie bei
Relationship-Specializations: erst `model.createSpecialization(name, typeKebab)` (nicht idempotent →
`try/catch`), dann zuweisen; Leeren mit `null`, nicht `""`.
Siehe error-log 2026-09-04 „Roundtrip-Stabilität" und patterns „Specialization ist ein natives Attribut".

### Verschachtelte Diagramm-Objekte: `bounds` sind PARENT-RELATIV, `.parent()` funktioniert
**Bestätigt (jArchi 1.11.0, GraalJS, Save→Reload-verifiziert, 2026-09-07).**
```js
var rootDO  = view.add(el, 50, 50, 1460, 610);          // absolut auf der Zeichenfläche
var childDO = rootDO.add(childEl, 40, 75, 260, 495);    // RELATIV zur linken oberen Parent-Ecke
childDO.bounds;   // -> {x:40, y:75, ...}  NICHT {x:90, y:125, ...}

$(childDO).parent().first();   // -> das Eltern-Diagramm-Objekt (Ebene 1: die View selbst)
//   nested  -> .type "capability" o. ä., .id = Concept-ID des Parents
//   Ebene 1 -> .type "archimate-diagram-model", .name = View-Name
```
⚠️ **Es gibt in 1.11.0 KEINE API, die die ABSOLUTE Position eines verschachtelten Objekts
liefert.** Wer damit rechnen muss, summiert die `bounds` der Elternkette selbst auf. Praktische
Folge fürs Layout: Objekte mit verschiedenen Eltern liegen in verschiedenen Koordinatensystemen
und dürfen nicht gemeinsam ausgerichtet/verteilt werden — vorher über `.parent()` prüfen.

### SWT/GUI headless: `Display.getCurrent()` ist KEIN Headless-Detektor
**Bestätigt (jArchi 1.11.0, GraalJS, 2026-09-07).** In der CLI-App existiert ein echtes Display.
```js
Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning();   // false headless  <- DAS nutzen
java.lang.System.getProperty("eclipse.application");           // "com.archimatetool.commandline.app"
typeof shell;                                                  // "undefined" headless
Java.type("org.eclipse.swt.widgets.Display").getCurrent();     // OBJEKT, nicht null (!)
Display.getCurrent().getActiveShell();                         // null headless
```
Details + Messwerte: error-log 2026-09-07, Muster in patterns.md („Mehrfeld-Eingabedialog").

## Headless erkennen (verlässlich)
```js
Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning();   // false headless  <- DAS nutzen
Java.type("org.eclipse.swt.widgets.Display").getCurrent();     // OBJEKT, nicht null -> untauglich
```
In `try/catch` wickeln: die Klasse ist im CLI-Produkt nicht immer auflösbar, `catch` -> `false`.
Damit lässt sich eine GUI-Sicherheitsabfrage behalten, ohne die CLI zu blockieren — siehe
patterns.md „Dialog nur in der GUI zeigen".

## `load()` und Scope
`load(pfad)` wertet das geladene Skript im **globalen** Scope aus — auch wenn der Aufruf in einer
Funktion oder IIFE steht. Ein `var X = …` im geladenen Skript ist danach global sichtbar.
(Verifiziert headless, jArchi 1.11.0, GraalJS, 2026-09-15 über 43 Skripte.)
Praktisch: der Ladeblock darf gekapselt werden, ohne dass die Abhängigkeiten verlorengehen.

## Es gibt KEINE Layer-Information am Element-Proxy
`element.layer` ist **undefined** (verifiziert 2026-09-15, jArchi 1.11.0, GraalJS). Der Proxy
trägt nur: `compareTo, delete, duplicate, equals, getConcept, getDocumentation, getId,
getJunctionType, getLabelExpression, getLabelValue, getModel, getName, getSpecialization,
getType, hashCode, merge, prop, removeProp, set*`.

Wer nach ArchiMate-Schicht gruppieren will, braucht eine eigene Typ→Schicht-Tabelle aus der
Spezifikation (acht Schichten, ändert sich nicht). Unbekannte Typen defensiv auf "other"
abbilden und einmalig warnen.

**Erfahrung aus der Praxis (2026-09-15):** In einem Skript für radiale Kontext-Views wurde eine solche
Schichtausrichtung gebaut und wieder **zurückgebaut**. Grund: drängt man die Blöcke in
Schichtsektoren, stehen die Typ-Blöcke nicht mehr getrennt nebeneinander (schlechter selektierbar)
und die Verbindungen vom Zentrum laufen quer über benachbarte Blöcke. Eine gleichmäßige
Verteilung über 360° ist für radiale Kontext-Views die bessere Wahl.

## `exit()` ist abfangbar — Abbruchpfade sind testbar
`exit()` wirft intern `__EXIT__` (verifiziert 2026-09-15, jArchi 1.11.0, GraalJS). Ein Probe-
Skript, das ein Produktivskript per `load()` fährt, wird von dessen `exit()` sonst **mit**
beendet — alle folgenden Assertions fallen still unter den Tisch.

```js
function runScript() {
    try { load(SCRIPT); return true; }
    catch (e) {
        if (String(e).indexOf("__EXIT__") >= 0) return false;   // sauberer Abbruch
        throw e;                                                // echter Fehler
    }
}
```
Damit lässt sich prüfen, **dass** ein Skript abbricht und dass es dabei nichts verändert hat —
per Probe-Skript, das das Produktivskript lädt. Nicht mit `throw` verwechseln: das reißt bei GraalJS
die Engine mit einer PolyglotException herunter, `exit()` nicht.

## Nesting: Kind an das ELTERN-Objekt hängen, nicht an die View
```js
var dParent = view.add(parentEl, 10, 10, 400, 300);
var dChild  = dParent.add(childEl, 20, 40, 150, 60);   // ECHT verschachtelt, Koords RELATIV
view.add(rel, dParent, dChild);                        // Beziehung trotzdem zeichnen
```
- `view.add(child, x, y, …)` mit Koordinaten *innerhalb* des Elternrechtecks sieht auf dem Canvas
  gleich aus, ist aber **kein** Nesting: beide Objekte hängen an der View, das Kind bleibt beim
  Verschieben des Elternobjekts liegen. Genau dieser Fehler steckte bis 2026-09-15 in einem
  produktiven Nesting-Skript.
- Prüfen lässt sich echtes Nesting über `$(dChild).parent().first()` — das muss das **Elternobjekt**
  sein (z. B. `capability`), nicht `archimate-diagram-model`.
- `view.add(rel, dParent, dChild)` funktioniert auch bei verschachtelten Objekten. Archi blendet die
  Linie aus, solange verschachtelt wird; löst jemand die Verschachtelung auf, ist sie da. Ohne diese
  Zeile geht die Beziehung beim Umordnen **spurlos** verloren.
- `$(einArray)` liefert **keine** jArchi-Collection. Arrays direkt durchlaufen (`.length`/`[i]`)
  oder per `typeof x.each === "function"` unterscheiden.

## Verbindungs-Enden müssen zur Beziehung passen
`view.add(rel, srcDO, tgtDO)` prüft die Richtung: `srcDO` muss das Objekt von `rel.source` zeigen,
`tgtDO` das von `rel.target`. Sonst:

```
ArchiScriptException: Invalid connection, source and target must match relationship source and target
```
Die Enden also **aus der Beziehung** ableiten, nicht aus dem Layout — sobald man einer Hierarchie
*entgegen* der Beziehungsrichtung folgt (Kinder = Quellen eingehender Relationen), sind Eltern und
Kind genau vertauscht:
```js
if (rel.source.id === childConcept.id) { view.add(rel, childDO, parentDO); }
else                                   { view.add(rel, parentDO, childDO); }
```
Aufgetreten 2026-09-15 beim Bau eines Nesting-Skripts für eingehende Relationen.

## Typkonvertierung: `concept.type = "..."` — ersetzt das Element, **neue ID**
Verifiziert 2026-09-21 auf jArchi 1.12.0 / GraalVM, headless. Der Zuweisungs-Operator funktioniert,
konvertiert aber **nicht in-place**: Archi legt ein neues Objekt an und vergibt eine **neue ID**.

```js
var e = ...;                 // id-f66bc255...
e.type = "node";
// e zeigt jetzt auf das NEUE Objekt: e.type === "node"
// ABER: e.id === "id-ba233b1f..."  -> die alte ID ist im Modell nicht mehr auflösbar
```

| bleibt erhalten | ändert sich |
|---|---|
| Name, Dokumentation, **alle Properties** (inkl. eigener ID-Properties), Relationen, View-Referenzen | **die Archi-ID** |

**Konsequenz:** alles, was Archi-IDs nach außen trägt (Export, Abgleich mit Fremdsystemen,
ID-Mappings), bricht bei einer Konvertierung still. Als stabilen Schlüssel eine eigene
Custom-Property (z. B. `Custom-ID`) verwenden — die überlebt die Konvertierung — und den
ID-Wechsel protokollieren.

**Die Specialization geht verloren.** Verifiziert: nach `e.type = "node"` ist `e.specialization` leer.
Das ist kein Bug, sondern Absicht — auch Archis eingebautes *Set Concept Type* kopiert das Profil
bewusst nicht (der Profiltyp hängt an der Concept-Klasse). Spezialisierte Elemente brauchen nach
der Konvertierung eine **neu gesetzte** Specialization (die für den neuen Typ vorher per
`createSpecialization` angelegt sein muss).

**Unterschied zu Archis eingebautem *Set Concept Type* (seit Archi 5.1):** würden durch den Typwechsel
Relationen ungültig, degradiert **Archi** sie automatisch zu `association-relationship`, **jArchi**
bricht dagegen ab:
```
ArchiScriptException: Cannot set type to business-object because it will result in invalid relations
```
Die Skript-Variante ist also strenger. Vorher mit `isAllowedRelationship(...)` prüfen (s. u.).

**Next to a Junction the class check is not enough, and a failure leaves an orphan** (verified 2026-10-14, jArchi
1.12.0, error-log "Validator oracle"). The pre-check (`isAllowedSetType`) compares classes only, but the conversion
then moves every relationship end with `setSource/setTarget`, which apply the full junction rules:
```
ArchiScriptException: Attempt to set source of AssignmentRelationship to business-role: Conv will create invalid relationship between business-role: Conv and junction: J
```
At that point the new element already exists: the model keeps the old element with its relationships **and** a new
element of the target type with the same name and no relationships. Catch the exception and delete that orphan.

## `$.model.isAllowedRelationship(relType, srcType, tgtType)` — nimmt Typ-**Strings**
Prüft eine Relation, **ohne** sie anzulegen — ideal für Vorabprüfungen vor einer Konvertierung:
```js
$.model.isAllowedRelationship("composition-relationship", "capability", "capability");       // true
$.model.isAllowedRelationship("triggering-relationship", "business-object", "business-actor"); // false
```
Muster (aus dem Community-Script-Pack): vor `e.type = X` alle ein- und ausgehenden Relationen gegen
den **Zieltyp** prüfen und ungültige vorher zu `association-relationship` degradieren — sonst weist
die API sie beim Umbau ab.
