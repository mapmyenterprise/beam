# Testmodelle – Übersicht & Skript-Abdeckung

Welche Modelle es gibt, wie sie entstehen und welche Test-/Probe-Skripte gegen welches Modell
laufen. Real-Archi dient hier als **Test-Orakel**: es erzeugt und verifiziert Referenz-`.archimate`-
Dateien für den Rust/WASM-Modeller.

Alle Modelle in `tests/models/` sind per `.gitignore` ausgenommen und **reproduzierbar** über die
`tests/build-*.ajs`-Skripte. Nur dorthin wird geschrieben (Sandbox).

## Inventar

| Modell | Name | Elem. | Rel. | Views | Entsteht durch | Besonderheit |
|---|---|---:|---:|---:|---|---|
| `tests/models/broken-test.archimate` | BROKEN-TEST | 8 | 4 | 0 | `tests/build-broken-model.ajs` | **Absichtlich defektes Mini-Modell** für Fehlerpfade (s. u.). |
| `tests/models/convert-probe.archimate` | BROKEN-TEST | 8 | 4 | 0 | Kopie von `broken-test.archimate` | Wegwerf-Kopie für schreibende Probes (z. B. Typkonvertierung `concept.type = …`). Bei Bedarf neu kopieren. |
| `tests/models/generated.archimate` | SAMPLE-FROM-SPEC | 9 | 8 | 1 | `tests/build-from-spec.ajs` + `tests/spec/sample.json` | Aus JSON-Spec generiert: Elemente über mehrere Schichten, 2 Specializations, genestete View mit Verbindungen. |

Committete Referenz-Fixtures (nicht gitignored) liegen in `tests/fixtures/`, alle von echtem Archi
erzeugt und von den Rust-Tests per `include_str!` gelesen:

| Fixture | Erzeugt von | Prüft (Rust) |
|---|---|---|
| `basic.archimate` | `build-fixture-basic.ajs` | Round-Trip, View-Geometrie (`tests/roundtrip.rs`); auch read-only Ziel für Style-/View-Probes |
| `relationship-matrix.csv` | `build-fixture-relationship-matrix.ajs` | kompilierte Relationship-Matrix, Zelle für Zelle (`tests/rules_oracle.rs`) |
| `junctions.archimate` + `junctions-candidates.csv` | `build-fixture-junctions.ajs` | Junction-/Endpoint-Regeln gegen `createRelationship`-Urteile (`tests/rules_oracle.rs`) |
| `expected/structure.archimate` | `build-fixture-structure.ajs` (aus `basic.archimate`) | Struktur anlegen wie Palette/Baum: User-Ordner, View im Unterordner, Group/Note mit Default-Größe, genestetes Element, ArchiMate- und Plain-Connection, Concepts in User-Ordner verschieben, View und User-Ordner (Kaskade) löschen. Defaults: `knowledge/archi-internals/diagram-model.md` §11 (noch kein Rust-Test) |
| `expected/reconnect-before.archimate` → `expected/reconnect.archimate` | `build-fixture-reconnect.ajs` (aus `basic.archimate`) | Relationship-Enden umhängen (`rel.source/target = x`) mit Propagation in alle Views. `-before` = Startzustand (basic + Customer/Buyer/Shop App/Order Service mit ihren Verbindungen auf Second View, Association Sales → Assignment-Verbindung, „Payment Service“ ohne View). Szenarien: A Quelle umhängen (eine View, verschoben), B Ziel umhängen (Main verschoben, Second gelöscht samt angehängter Association-Verbindung), C Ziel auf Konzept ohne View (überall gelöscht), D ungültig (Fehlertext, unverändert). Jedes Konzept höchstens einmal pro View. Details: `knowledge/archi-internals/commands-and-editing.md` §4.3 (noch kein Rust-Test) |
| `expected/specializations.archimate` (**ZIP**, `binary` in `.gitattributes`) + `expected/specializations-noimages.archimate` (XML) + `expected/specializations-main-view.png` | `build-fixture-specializations.ajs` (aus `basic.archimate` + `images/red-circle-32x32.png`, `images/blue-rect-48x24.png`) | Specializations/Profile und Bilder. ZIP: VIP (BusinessActor, ohne Bild) an Customer, Gateway (ApplicationComponent, rotes Bild) an Shop App, Owner (ServingRelationship) an Serving Order Service → Place Order; Main View: Shop App-Figur mit Default-`imageSource` (Profilbild), Order Service-Figur mit eigenem blauen Bild, `imageSource` 1, `imagePosition` 8; ein DiagramModelImage (blau, 700,40, 200×150, per Palette-Factory + Reflection). Variante ohne Bilder: nur VIP und Owner, Plain-XML. PNG: Main View des ZIP nach Reload gerendert, 100 % (880×640). Bild-Eintragsnamen (UUID) und ZIP-Bildreihenfolge ändern sich bei jedem Lauf. Format: `knowledge/archi-internals/file-format.md` §4.1–4.2, `diagram-model.md` §12 (noch kein Rust-Test) |
| `expected/viewpoint-matrix.csv` + `expected/viewpoint-main-view.archimate` + `expected/viewpoint-main-view.png` | `build-fixture-viewpoints.ajs` (from `basic.archimate`) | Viewpoints. CSV (LF, `-text`): `viewpoint,name,type,allowed`, 26 viewpoints in `getAllViewpoints()` order (None `""` first, then by name) × 72 types (61 elements incl. Junction + 11 relationships, kebab names, sorted by EClass name) = 1872 rows; jArchi `isAllowedConceptForViewpoint` cross-checked against `Viewpoint.isAllowedConcept`. Model: `basic.archimate` with Main View `viewpoint="application_cooperation"` (one-line diff; IDs stable). PNG: that view rendered with ghosting, scale 1, `scaleImageExport` off (805×640). Facts: `knowledge/archi-internals/diagram-model.md` §9.1. Rust test: `crates/archimate-core/tests/viewpoints_oracle.rs` |
| `conn-to-conn.archimate` + `expected/conn-to-conn-main-view.png` | `build-fixture-conn-to-conn.ajs` (new model, no input) | Connections that end on connections (association → relationship). Model "Fixture Conn To Conn", view "Main View", all figures 120×55: A Actor→Role assignment (straight) + App→assignment association; B Process→Object access with 1 bendpoint (3 points, midpoint = bendpoint) + Server→access association; C Event→Step triggering named "on time" + Rule→triggering association with 1 bendpoint (created GUI-style against Archi's reference point). The script prints Archi's computed polylines, figure bounds and reference points (`OUT|geom`). PNG: rendered after reload with draw2d autoscale off (`draw2d.enableAutoscale=false`) and `scaleImageExport` off, i.e. Archi at 100 %, scale 1, margin 10 (700×795, PNG = model − 30). Facts: `knowledge/archi-internals/diagram-model.md` §5.1 (no Rust test yet) |
| `anchors.archimate` + `expected/anchors-geometry.txt` (LF, `-text`) + `expected/anchors-main-view.png` | `build-fixture-anchors.ajs` (new model, no input) | Connection end points on figures (Archi defaults: `OrthogonalAnchor` everywhere, Junction `EllipseAnchor`). Model "Fixture Anchors", view "Main View", 92 connections, one case per 420×320 cell, element names "<case> S/T", unnamed associations (plain connections for Group/Note): R01–R18 rectangles (all relative positions, larger, touching, odd sizes, 1 px overlap, overlapping); P/E/F/S/C/W 01–04 arc-20 types (corner-zone overlap, diagonal); SV01–06 service type 1, V01–06 value type 1 (ellipse), PT/FT 01–03 process/function type 1; J01–05 junction, G01–04 group (G04 in the tab row), N01–03 note, GR01 grouping; B01–09 one/two bendpoints (created GUI-style); X01–03 nested (group, element, two levels); FAN01–03 several connections per pair (FanRouter middle point, not in the model). TXT: `conn=…\|source=…\|target=…\|points=x,y …\|bounds=x,y,w,h\|case=…` in case order, model coordinates at 100 %. The script checks every end point against a JS port of the anchors (184/184). PNG: autoscale off, scale 1, margin 10 (2520×5395, PNG = model − 30). Facts: `knowledge/archi-internals/diagram-model.md` §5.2 |
| `validator.archimate` + `expected/validator-fixture.txt` (LF, `-text`) | `build-fixture-validator.ajs` (new model, no input), then `probe-validator.ajs -Model tests/fixtures/validator.archimate` | Archi's model Validator (hammer). Model "Fixture Validator": one named case per checker rule: "Unused Actor", a second unnamed Business Object (unused + duplicate), "Unused Triggering"; "Empty View"; "Viewpoint View" (application_cooperation: "VP Allowed App", "VP Forbidden Actor", "VP Forbidden Process" in a group); "Nesting View" with "Nest <case> Parent/Child" for NoRel, Assoc, Comp, CompElsewhere, Reversed, ReversedElsewhere, SpecWrong, SpecRight, Mixed, plus nested junctions and an element in a group; duplicates "Dup Same Type" ×2, "Dup Different Type" (actor + role), two unnamed Business Objects, two unnamed junctions; "Junction Mixed" (Location composition + triggering, built by jArchi); "Junction Invalid" (realization to a Business Object, then Location composition: Archi-created, Validator-illegal); "Invalid Triggering" (Business Object → Business Actor) and "Self Ref Association" (actor → its own assignment), both added on the EMF side because jArchi refuses them. TXT: `OUT\|<category>\|<issue class>\|<name>\|<description>\|<object id>` + `OUT\|explain\|<explanation>` per issue, in Archi's order (20 issues: Errors 5, Warnings 9, Advice 6). Facts: `knowledge/archi-internals/validator.md` |
| `expected/validator-basic.txt` (LF, `-text`) | `probe-validator.ajs -Model tests/fixtures/basic.archimate` | Validator on `basic.archimate`: 2 unused elements, 2 unused relationships, 1 visual nesting (Shop App in App Server). Same format |
| `labels.archimate` + `expected/labels.txt` (UTF-8, LF, `-text`) + `expected/labels-view.png` | `build-fixture-labels.ajs` (new model, no input) | Label expressions (`TextRenderer`). Model "Fixture Labels" (purpose in Markdown, properties Version, Banner = `Model says ${name}`): 153 objects with a `labelExpression` feature, one case each: 147 in 330×180 cells of "Labels View" (viewpoint `layered`, so nothing is ghosted) plus 1 in "Second View" (`application_cooperation`, in user folder "Labelled Views"), 1 in "Plain View" (no viewpoint) and 4 folders ("Labelled Business" with sub folders "Inner" (no own expression) and "Own Expression", "Labelled Relations", "Labelled Views"). Covers every renderer (name, documentation incl. 34 Markdown snippets on "MD &lt;key&gt;" Business Objects, type, specialization, properties incl. duplicates/empty/key with spaces or `:`/value without `value` attribute, content, strength, accessType ×4, viewpoint, if/nvl, wordwrap), every prefix (`$model`, `$view`, `$mfolder`, `$vfolder`, `$parent`, `$source`, `$target`, `$<type>:source/target` with diagram and model-only relationships, `$connection:source/target`), recursion (settling, self/2-cycle literal, chain of 8 ok, chain of 9 and growing value → `*** Recursion Error in Label Expression ***`), escapes, unknown tokens, nesting (element/group/two levels), notes, groups, view references, plain connections, association to a connection, a serving connection with `nameVisible` false. TXT: `OUT\|label\|<id>\|<EMF class>[/<concept class>]\|<expression>\|<labelValue>` per object in document order, plus 8 `OUT\|tree\|<id>\|<class>\|<ancestor folder expression>\|<renderWithExpression>` for concepts/views under a folder with an expression; `\` `CR` `LF` escaped as `\\` `\r` `\n`; the value is the last field and may contain `\|` (tables). PNG: Labels View after reload, autoscale off, `scaleImageExport` off, scale 1, margin 10 (1980×4500). Facts: `knowledge/archi-internals/labels.md` |
| `templates/customizable-report.architemplate` | copied unchanged from `sources/archi/com.archimatetool.templates/templates/` (Archi ships it, MIT) | Archi's own model template: manifest (CRLF, `&#xD;` in the description), two thumbnails (key = `Thumbnails/2.png`), old model (version 4.6.0, 8-character ids). Used by `crates/archimate-core/tests/template.rs` and `web/e2e/templates.spec.ts` |
| `exchange/` (CSV, Open Exchange XML, Model-Import-Merge) | Archi-CLI-Provider, Kommandos in `exchange/README.md`; `exchange/merge-source.archimate` von `build-fixture-merge-source.ajs` | Import/Export-Features (noch keine Rust-Tests) |

Fixtures nur bewusst neu erzeugen (IDs ändern sich bei jedem Lauf).

### Defekte in `broken-test.archimate` (gezielt eingebaut)
| Defekt | Details | Testet |
|---|---|---|
| Composition-**Self-Loop** | 1 Capability auf sich selbst (ArchiMate-valide) | Zyklenrobustheit jeder Composition-Traversierung (`probe-composition-cycles`, `probe-guarded-traversal`) |
| Composition-**2-Knoten-Zyklus** | Cycle A ↔ Cycle B | dito |
| **Ungültige Relation** | `triggering-relationship` business-object → business-actor (per XML injiziert, `id=rel-invalid-xml-1`) | Validierung/Import-Robustheit (`isAllowedRelationship`, Parser des Modellers) |
| **Custom-ID fehlt** | „App ohne Custom-ID" | ID-Property-Fehlerpfad NEW |
| **Custom-ID falsch** | „App falsche Custom-ID" = `FALSCH_00001` | ID-Property-Fehlerpfad UPDATE |
| **Custom-ID korrekt** | „App korrekte Custom-ID" = eigene Archi-ID | ID-Property-Fehlerpfad SKIP |

Neu bauen: `tools/run-jarchi.ps1 -Script tests/build-broken-model.ajs` (ohne `-Model`).

## Build-Skripte (ohne `-Model` starten)
| Skript | Output | Zweck |
|---|---|---|
| `tests/build-broken-model.ajs` | `tests/models/broken-test.archimate` | Fehlerpfade: Self-Loop, Zyklus, ungültige Relation (XML-Postprocessing), ID-Property-Varianten |
| `tests/build-from-spec.ajs` | `tests/models/generated.archimate` | JSON → Modell + genestete, eingefärbte View; belegt *Specialization erst anlegen, dann zuweisen* und echtes Nesting via `parentDO.add` |

## Probe-Skripte (read-only, mit `-Model`)
| Probe | Modell | Prüft |
|---|---|---|
| `tests/probe-model-info.ajs` | beliebig | Kennzahlen: Elemente/Relationen/Views nach Typ, Specializations, ID-Präfixe, Property-Keys, Composition-Self-Loops, Views mit Nesting, ungültige Relationen. Grundlage dieser Tabelle. |
| `tests/probe-composition-cycles.ajs` | **broken-test** | findet alle Composition-Zyklen zwischen Capabilities (erwartet: 1 Self-Loop + 1 2er-Zyklus) |
| `tests/probe-guarded-traversal.ajs` | **broken-test** | sucht dynamisch eine Capability mit Self-Loop und beweist, dass die Traversierung mit Visited-Set terminiert |
| `tests/probe-validator.ajs` | beliebig (`basic.archimate`, `validator.archimate`) | runs Archi's real Validator (hammer bundle via OSGi `loadClass` + reflection) with default preferences (stops if a checker switch differs) and prints every issue as `OUT\|…` lines; the OUT lines are `tests/fixtures/expected/validator-*.txt`. Saves nothing. |
| `tests/probe-style-properties.ajs` | `tests/fixtures/basic.archimate` (braucht Diagramm-Objekte) | welche Appearance-Properties auf Diagramm-Objekten setzbar sind (OK/NOOP/THROW). Read-Back im selben Prozess — für Persistenz zusätzlich Save→Reload prüfen (knowledge/error-log 2026-06-19). Speichert nicht. |

> ⚠️ **Single-Instance-Lock:** Wenn die Archi-**GUI mit demselben Workspace geöffnet** ist, kann
> der Headless-Lauf am Workspace-Lock scheitern. Vor Headless-Tests die Archi-GUI schließen
> (oder eine separate `-data`-Location verwenden, siehe knowledge/headless-cli.md).

## Aktualisieren
```powershell
powershell -ExecutionPolicy Bypass -File "tools\run-jarchi.ps1" `
  -Script "tests\probe-model-info.ajs" -Model "tests\models\<modell>.archimate" -TimeoutSec 120
```
