# jArchi API – Cheatsheet

Compact, growing reference. Full docs: https://github.com/archimatetool/archi-scripting-plugin/wiki
Engine and headless quirks → [engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md), [headless-cli.md](headless-cli.md).

## Selectors `$(...)`
```js
$("element")                 // all elements
$("relationship")            // all relationships
$("business-actor")          // by type
$(".Kundenname")             // by name
$("#id-1234")                // by ID
$("folder")                  // folders
$(selection)                 // current selection (GUI; empty headless)
$("view")                    // all views
```
Chaining/navigation:
```js
$("business-actor").children()
$(element).outRels()         // outgoing relationships
$(element).inRels()          // incoming relationships
$(element).rels()            // all relationships
$(element).objectRefs()      // diagram references
```

## Collection methods
```js
coll.size()
coll.first()
coll.each(function(o){ ... })
coll.filter(function(o){ return o.name.startsWith("X"); })
coll.filter("business-actor")
coll.add(otherColl)
coll.delete()                // deletes model objects – careful!
coll.clone()
coll.attr("name")            // bulk getter
```

## Element / relationship / view
```js
o.id            o.type            o.name = "neu"
o.documentation = "..."
o.prop("key")               o.prop("key","val")     o.removeProp("key")
o.prop()                    // array of the property keys

model.createElement("application-component", "App")
model.createRelationship("serving-relationship", "", src, tgt)
model.createArchimateView("Name")
view.add(element, x, y, w, h)
view.createObject("group", x, y, w, h)
diagramObject.fillColor = "#ffcc00"
```

## Model / IO
```js
model.name
model.save()                         // GUI: current model
$.model.load("C:\\pfad\\m.archimate") // load a model
model.setAsCurrent?                   // (check version)
```

## Console / dialogs
```js
console.log("…"); console.error("…"); console.clear();
console.show(); console.hide();      // GUI; no-op headless
window.alert("…");                   // GUI only – avoid headless!
var s = window.prompt("Frage","default");  // GUI only
```

## Java interop (instead of npm)
```js
var Files = Java.type("java.nio.file.Files");
var Paths = Java.type("java.nio.file.Paths");
Files.writeString(Paths.get("out.txt"), "hallo");
```

> Entries marked "(check version)" must be verified against jArchi 1.11.0 and then hardened.

---

## ✅ CONFIRMED from 30 production scripts (2026-06-16)

### Collections — more methods
```js
coll.size()            coll.length          // both work (length = array-like)
coll.first()           selection.first()    // .first() also exists directly on selection
coll.get(i)            // raw object at index i
coll.not(otherColl)    coll.not("relationship")   // exclusion
coll.is("element")     // type test -> bool
coll.isEmpty()         // bool
coll.add(concept)      // appends, but returns `true` (ArrayList.add), NOT the collection; no dedup (oracle 2026-10-14)
coll.find()            coll.find("concept") / .find("element") / .find("relationship")
$("#null")             // empty collection (trick for collecting)
$("#" + id)            // selection by ID
$("concept")           // ALL concepts (elements + relationships)
```

### Folders (`FolderProxy`) and model nodes — verified headless 1.11.0 / GraalJS (2026-09-15)
```js
$("folder")                    // ALL folders, including nested subfolders
$(folder).children()           // direct children: concepts AND subfolders (type === "folder")
folder.createFolder("Name")    // create a subfolder  (model.createFolder does NOT exist!)
folder.add(concept)            // MOVE a concept into this folder
folder.concept                 // undefined -> a folder is not a concept
model.type                     // "archimate-model"
$(model).first().id === model.id   // true -> both ways identify the model node
```
> ⚠️ For "all concepts of a folder" use **`$(folder).children()` recursively**, NOT
> `$(folder).find("element")`: `find()` also returns **diagram objects** and so pulls in concepts
> from views that are not in this folder (see the note at `$(m).find(...)`).
> Pattern: patterns.md "Resolving the selection scope".

### Element / relationship
```js
el.specialization              // read; set with a string OR null (clear = null!)
el.prop()                      // array of all property keys
el.prop(key) / el.prop(key,String(val)) / el.removeProp(key)
// prop(k,v) updates EVERY existing key k; to append a duplicate: el.prop(k, v, true)
// all values of a key: el.prop(k, true) -> list. An empty key "" works (only null is ignored).
// Archi does NOT write empty strings (key, value, name, documentation, purpose) into the XML
// (EMF default ""), verified 1.12.0 headless, tests/build-fixture-properties.ajs
rel.source  rel.target         // readable AND settable
rel.type = "association-relationship"   // type is settable (careful: intermediate states are invalid)
$(el).rels() / .outRels(type) / .inRels(type)   // relationships
$(el).objectRefs()             // all visual occurrences across ALL views
$(el).viewRefs()               // views that contain the concept
```

### Views and diagram objects
```js
var v   = model.createArchimateView(name);
var dо  = v.add(element, x, y, w, h);       // place an element -> diagram object
v.add(relationship, sourceDO, targetDO);    // connection between two diagram objects
parentDO.add(element, x, y, w, h);           // NESTING: child IN parent (coords relative!) – VERIFIED
// NOTE: parentDO.children() does NOT exist on the diagram object proxy (Unknown identifier).
dо.fillColor = "#ffcc00";
dо.fontSize *= 2;
var b = dо.bounds; b.x*=2; b.y*=2; b.width*=2; dо.bounds = b;   // bounds = snapshot, assign it again!
// bounds is a Java map: b.x works, JSON.stringify(b) == "{}" and Object.keys(b) = Java methods (oracle 2026-10-14, error-log)
// Colour getters never return null: unset fillColor -> default (e.g. "#ffffb5"); fillColor = null resets
dо.deleteAllBendpoints();
dо.relativeBendpoints;                       // [{startX,startY,endX,endY}, ...]
dо.addRelativeBendpoint({startX,startY,endX,endY}, index);
v.viewpoint                                  // Java map {id, name}; without a viewpoint id "" name "None"; JSON.stringify -> "{}"
v.viewpoint = "layered"                      // by id; unknown id -> silently "None" (no exception) -> read the id back
$(".Main View").attr("viewpoint", "technology")  // attr form on a collection; .attr("viewpoint").id reads
v.isAllowedConceptForViewpoint("location")   // bool; unknown type name -> false (tests/jarchi-oracle/viewpoint.ajs)
connection.concept                           // view connection -> model relationship
connection.source.concept / connection.target.concept
v.add(rel, srcDO, otherConnection)           // end on a connection (association to a relationship): the
                                             // connection proxy is a valid end, bendpoints via addRelativeBendpoint
$(view).find("relationship")                 // visual connections in views
```

### Model validation / low level
```js
$.model.isAllowedRelationship(type, sourceType, targetType)   // ArchiMate rule check -> bool
// ⚠️ WRONG (verified 1.11.0, 2026-06-19): model.getArchiRepository() does NOT exist
//    ("Unknown identifier"). Likewise NOT exposed: ref.getEObject(), ref.getModelObject().
//    getEObject() cannot be called directly (protected). CORRECTION 2026-10-14 (1.12.0/GraalJS, headless):
//    it does work via reflection -> patterns.md "EMF object behind a proxy":
//      var gm = Java.type("com.archimatetool.script.dom.model.EObjectProxy").class.getDeclaredMethod("getEObject");
//      gm.setAccessible(true); var eo = gm.invoke(proxy);   // changes to the EObject: no undo/command stack
$(eObject).get(0)                            // wrap an EMF EObject back into a jArchi object
concept.merge(otherConcept)                  // merge two concepts
```

### Creating / saving a model
```js
var m = $.model.create("Name");              // new, empty model (headless without --loadModel)
m.createSpecialization("My-Application", "application-component");  // create FIRST …
var e = m.createElement("application-component", "CRM");
e.specialization = "My-Application";         // … THEN assign (otherwise "doesn't exist. Create it first")
m.createRelationship(type, name, src, tgt);
$(m).find("element") / $(m).find("relationship")   // (also counts diagram objects in views!)
// also applies to type selectors: $(m).find("business-actor") returns concepts + diagram objects.
// Unambiguous: take o.concept (for a concept = itself) and deduplicate by id.
m.save("C:\\pfad\\modell.archimate");        // (in tests/.. via __DIR__ + "/models/..")
```
> ⚠️ **The proxy API enforces ArchiMate validity.** `createRelationship(...)` AND the
> `rel.type` setter throw `ArchiScriptException` for invalid combinations. `proxy.getEObject()`
> cannot be called directly (reflection workaround: patterns.md). → Invalid relationships only come via import; for fixtures inject them by
> XML postprocessing. Composition self-loops/cycles are valid → can be created normally.

### jArchi file system (`$.fs`) — confirmed present
```js
$.fs.writeFile(path, stringContent[, encoding])   // dom/jarchi/FS.java l.26/37
// jArchi 1.12.0 has ONLY writeFile. `$.fs.deleteFile` does NOT exist (an earlier note listing it was wrong);
// to delete a file use Java: Files.deleteIfExists(Paths.get(path)) (see jarchi-in-beam.md).
```

### Style/appearance properties on diagram objects — ALL persist (1.11.0 / GraalJS, 2026-06-19)
**Verified by save→reload** (not just read-back!) — corresponds 1:1 to Archi's "Appearance" tab.
Read-back alone is misleading (proxy shadow); proof only by saving + reloading (see error-log 2026-06-19).
**Set only via `$(concept).objectRefs()` or `$(selection)`** — via `$(view).find("element")` everything
except `fillColor` is a silent no-op (see error-log 2026-06-16).
Styling is **per diagram object (per view)** — to make it "the same everywhere", iterate over all `objectRefs()`.
```js
ref.fillColor      = "#rrggbb";   // Fill Colour
ref.opacity        = 0..255;      // Fill Opacity
ref.lineColor      = "#rrggbb";   // Line Colour
ref.lineWidth      = 1|2|3;       // Normal|Medium|Heavy
ref.outlineOpacity = 0..255;      // Line Opacity
ref.lineStyle      = 0|1|2;       // solid|dashed|dotted
ref.iconColor      = "#rrggbb";   // Icon Colour (empty = default)
ref.textAlignment  = 1|2|4;       // left|centred|right
ref.textPosition   = 0|1|2;       // top|middle|bottom
ref.fontSize       = 12;          // number
ref.fontName       = "Arial";
ref.fontStyle      = "normal"|"bold"|"italic"|"bold italic";
ref.fontColor      = "#rrggbb";   // Font Colour
ref.gradient       = -1|0|1|2|3;  // None | directions
ref.figureType     = 0|1;         // Figure tab: alternative notation
ref.labelExpression= "${name}";   // Label tab; also on notes, groups, view refs, connections, folders.
                                  // Concepts and Junction figures throw "Label expressions are not supported for ...";
                                  // "" removes the feature; ref.labelValue = Archi's rendered text
                                  // (knowledge/archi-internals/labels.md, error-log 2026-10-15)
conn.labelVisible  = false;       // connection label hidden (feature nameVisible=false); labelValue still rendered
ref.imagePosition  = 0..;         // Image tab (imageSource = image in the image store, separate)
ref.deriveLineColor = false;      // 1.12.0: feature deriveElementLineColor=false, so lineColor is used
                                  // (default true: line colour derived from the fill; error-log 2026-12-22)
note.borderType    = 0|1|2;       // note: dog ear | rectangle | none; group: 0 tabbed | 1 rectangle
junction.junctionType = "or";     // the element (not the figure): "and" | "or"
var legend = view.createObject("diagram-model-legend", x, y, 210, 320);  // Archi 5.10 legend (a note)
legend.options = { rows: 6, offset: 20, color: 0, sort: 0,       // NOT legendOptions (silent no-op)
                   showElements: true, showRelations: true,     // error-log 2026-12-22
                   showSpecializationElements: true, showSpecializationRelations: true };
```

### Images and specialization images (1.12.0 / GraalJS, headless, save→reload verified 2026-10-14)
Source: `dom/model/ArchimateModelProxy.java`, `ModelFactory.java`, `DiagramModelObjectProxy.java`.
Example: `tests/build-fixture-specializations.ajs`.
```js
var img = m.createImage("C:\\pfad\\bild.png");   // Java map {path, width, height}; path = "images/_<uuid>.png"
                                                 // same bytes -> same path (deduplicated)
var p = m.createSpecialization("Gateway", "application-component", img); // 3rd arg optional; only elements
                                                 // (no relationships/junction) may have an image
p.name / p.type / p.image                        // ProfileProxy; image = map or null
dmo.image = img;          // the diagram object's own image (path must be loaded in the model)
dmo.imageSource = 1;      // 0 = PROFILE (default), 1 = CUSTOM; only ArchiMate diagram objects
dmo.imagePosition = 8;    // 0..8 = TOP_LEFT..BOTTOM_RIGHT, 9 = FILL; default 2; out of range -> 0
dmo.showIcon              // feature iconVisible: 0 if-no-image (default), 1 always, 2 never
$.model.renderViewToFile(view, "x.png", "PNG", {scale: 1, margin: 10});
```
- With `imageSource` 0 the figure shows the image of the **first** specialization; `dmo.image` is not
  affected (the getter returns the own image, often `null`).
- Getters on objects without the feature return `-1` (`imageSource`, `imagePosition`) or `null` (`image`).
- **`view.createObject("diagram-model-image", …)` does not exist** — `createObject` only knows
  `diagram-model-note`/`note`, `diagram-model-legend`, `diagram-model-group`/`group`, otherwise
  `ArchiScriptException: Unsupported type`. Workaround via Archi's palette factory + reflection:
  patterns.md "EMF object behind a proxy".
- **`renderViewToFile` additionally scales with the display zoom** (pref `scaleImageExport`, default on
  on Windows/Mac): at 150 % Windows scaling, `scale: 1` yields 1.5 times the pixels. For a true 100 %,
  switch the pref off only for the render and reset it afterwards (error-log 2026-10-14).
- Even with `scaleImageExport` off, draw2d lays the figures out in display-zoom-scaled space, so anchors are
  rounded at HiDPI (1 px). For pixel-exact renders/geometry set the system property `draw2d.enableAutoscale=false`
  as the script's first statement (patterns.md "Archi's computed geometry", error-log 2026-10-14 "Connection-to-connection").

### Styling connectors (diagram connections) — a subset!
```js
$(rel).objectRefs().each(function(c){
  c.lineColor = "#5a5a58";   // ✅ persists
  c.lineWidth = 1|2|3;       // ✅ persists
  c.lineStyle = 0|1|2;       // ❌ SILENT NO-OP (reads undefined) — see error-log 2026-08-31
});
```
Set the line style of connectors only via XML postprocessing: `<feature name="lineStyle" value="0|1|2"/>`
in the `<sourceConnection>` (Archi keeps it on re-save). `model.getPath()` / `model.path`
return the model path also **headless** → postprocessing directly from the script is possible.

### View object type names (vary by Archi version!)
`"archimate-diagram-model"` (most common), `"diagram-model"`, `"canvas-model"`.

### Relationship specialization: ONLY `.specialization` (American spelling), not `.specialisation`
**Confirmed (jArchi 1.11.0, GraalJS, save→reload verified, 2026-09-04):** Unlike elements — where
`el.specialisation` (British) AND `el.specialization` (American) both exist as working alias
getters/setters — **relationship objects support ONLY `.specialization`** (American).
`rel.specialisation` (British) returns `undefined`.
```js
model.createSpecialization("Owner", "serving-relationship"); // create FIRST …
var rel = model.createRelationship("serving-relationship", "…", src, tgt);
rel.specialization = "Owner";  // … THEN assign (otherwise "doesn't exist. Create it first")
```
Order and pitfalls are identical to element specializations (see "Creating / saving a model"
above): first `createSpecialization(name, typeKebab)`, then assign. Survives saving + reloading
in a fresh process (no read-back artefact). See error-log 2026-09-04.

### `model.createSpecialization(name, type)` is NOT idempotent — try/catch is mandatory
**Confirmed (jArchi 1.11.0, GraalJS, 2026-09-04):** A second call with the same
`name`+`type` pair throws `ArchiScriptException: "The specialization '…' already exists for
concept type '…'"` — both on the first call, if the specialization already exists (e.g. natively in the
loaded model), and on every further call after that.
**Correction (2026-10-19, jArchi 1.12.0, error-log 2026-10-19):** existence *can* be checked:
`model.specializations` lists the model's specializations (`ProfileProxy`: `name`, `type`, `image` = `{path, width, height}` or `null`;
no `id`; verified headless), and `model.findSpecialization(name, kebabType)` returns one or `null`
(`dom/model/ArchimateModelProxy.java`; from the source, not run yet). The try/catch rule below still holds
for code that does not check first.
**Rule:** with dynamic/repeated use (e.g. on every element/relationship creation in an import
loop), ALWAYS wrap `createSpecialization(...)` in `try { } catch (e) { /* already exists,
normal case */ }` — never call it unprotected, otherwise the script aborts on the second
hit. Applies identically to element AND relationship specializations.

### Java interop (used in practice)
```js
var File = Java.type('java.io.File'); new File(p).mkdirs();
java.lang.System.getProperty("user.home" | "java.io.tmpdir" | "user.name")  // java.* directly
var s = new java.lang.String(bytes, StandardCharsets.UTF_8); s = String(s);  // -> JS string!
Java.type('java.lang.ProcessBuilder') + java.util.Scanner   // external processes (PowerShell)
// GUI file dialog NOT usable headless:
Java.type('org.eclipse.swt.widgets.FileDialog'); Display.getCurrent().getActiveShell();
```

### Element specialization: native attribute ≠ property — and `el[propKey]` never works
**Confirmed (jArchi 1.11.0, GraalJS, 2026-09-04).** On **elements** both spellings work as an alias
(`el.specialization` and `el.specialisation`) — unlike on relationships, where only the American
one works (see above). To be distinguished from this is a **property** of the same name such as
`Info.Specialization`, which many grown models maintain in addition: these are two completely
separate storage locations.
```js
el.specialization                                  // native ArchiMate attribute
el.prop("Info.Specialization")                     // property — completely independent of it
el["Info.Specialization"]                          // ALWAYS undefined: a property key is not a JS attribute
```
The third line is the actual trap: code of the form `element[field.propertyKey]` (e.g. behind an
`isCoreAttribute` flag) **never** reads anything useful, but does not fail either — it
silently returns `undefined`. Whoever writes specializations must address the attribute explicitly and
keep any existing property in sync separately. Order and pitfalls as with
relationship specializations: first `model.createSpecialization(name, typeKebab)` (not idempotent →
`try/catch`), then assign; clear with `null`, not `""`.
See error-log 2026-09-04 "Roundtrip-Stabilität" and patterns "Specialization is a native attribute".

### Nested diagram objects: `bounds` are PARENT-RELATIVE, `.parent()` works
**Confirmed (jArchi 1.11.0, GraalJS, save→reload verified, 2026-09-07).**
```js
var rootDO  = view.add(el, 50, 50, 1460, 610);          // absolute on the canvas
var childDO = rootDO.add(childEl, 40, 75, 260, 495);    // RELATIVE to the parent's top left corner
childDO.bounds;   // -> {x:40, y:75, ...}  NOT {x:90, y:125, ...}

$(childDO).parent().first();   // -> the parent diagram object (level 1: the view itself)
//   nested  -> .type "capability" or similar, .id = concept ID of the parent
//   level 1 -> .type "archimate-diagram-model", .name = view name
```
⚠️ **In 1.11.0 there is NO API that returns the ABSOLUTE position of a nested object.**
Whoever needs it adds up the `bounds` of the parent chain themselves. Practical
consequence for layout: objects with different parents are in different coordinate systems
and must not be aligned/distributed together — check via `.parent()` first.

### SWT/GUI headless: `Display.getCurrent()` is NOT a headless detector
**Confirmed (jArchi 1.11.0, GraalJS, 2026-09-07).** A real display exists in the CLI app.
```js
Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning();   // false headless  <- USE THIS
java.lang.System.getProperty("eclipse.application");           // "com.archimatetool.commandline.app"
typeof shell;                                                  // "undefined" headless
Java.type("org.eclipse.swt.widgets.Display").getCurrent();     // OBJECT, not null (!)
Display.getCurrent().getActiveShell();                         // null headless
```
Details + measurements: error-log 2026-09-07, pattern in patterns.md ("Multi-field input dialog").

## Detecting headless (reliably)
```js
Java.type("org.eclipse.ui.PlatformUI").isWorkbenchRunning();   // false headless  <- USE THIS
Java.type("org.eclipse.swt.widgets.Display").getCurrent();     // OBJECT, not null -> unusable
```
Wrap it in `try/catch`: the class cannot always be resolved in the CLI product, `catch` -> `false`.
This keeps a GUI safety prompt without blocking the CLI — see
patterns.md "Show a dialog only in the GUI".

## `load()` and scope
`load(path)` evaluates the loaded script in the **global** scope — even if the call is inside a
function or IIFE. A `var X = …` in the loaded script is globally visible afterwards.
(Verified headless, jArchi 1.11.0, GraalJS, 2026-09-15 over 43 scripts.)
In practice: the load block can be encapsulated without losing the dependencies.

## There is NO layer information on the element proxy
`element.layer` is **undefined** (verified 2026-09-15, jArchi 1.11.0, GraalJS). The proxy
only carries: `compareTo, delete, duplicate, equals, getConcept, getDocumentation, getId,
getJunctionType, getLabelExpression, getLabelValue, getModel, getName, getSpecialization,
getType, hashCode, merge, prop, removeProp, set*`.

Whoever wants to group by ArchiMate layer needs their own type→layer table from the
specification (eight layers, does not change). Map unknown types defensively to "other"
and warn once.

**Practical experience (2026-09-15):** In a script for radial context views, such a
layer alignment was built and then **reverted**. Reason: if the blocks are pushed into
layer sectors, the type blocks no longer stand separately side by side (harder to select)
and the connections from the centre run across neighbouring blocks. An even
distribution over 360° is the better choice for radial context views.

## `exit()` can be caught — abort paths are testable
`exit()` internally throws `__EXIT__` (verified 2026-09-15, jArchi 1.11.0, GraalJS). A probe
script that runs a production script via `load()` is otherwise terminated **together with** its
`exit()` — all following assertions silently fall away.

```js
function runScript() {
    try { load(SCRIPT); return true; }
    catch (e) {
        if (String(e).indexOf("__EXIT__") >= 0) return false;   // clean abort
        throw e;                                                // real error
    }
}
```
This allows checking **that** a script aborts and that it changed nothing while doing so —
via a probe script that loads the production script. Do not confuse with `throw`: with GraalJS that
brings the engine down with a PolyglotException, `exit()` does not.

## Nesting: attach the child to the PARENT object, not to the view
```js
var dParent = view.add(parentEl, 10, 10, 400, 300);
var dChild  = dParent.add(childEl, 20, 40, 150, 60);   // REALLY nested, coords RELATIVE
view.add(rel, dParent, dChild);                        // draw the relationship anyway
```
- `view.add(child, x, y, …)` with coordinates *inside* the parent rectangle looks the same
  on the canvas but is **not** nesting: both objects hang on the view, the child stays where it is
  when the parent is moved. Exactly this mistake was in a productive nesting script until 2026-09-15.
- Real nesting can be checked via `$(dChild).parent().first()` — that must be the **parent object**
  (e.g. `capability`), not `archimate-diagram-model`.
- `view.add(rel, dParent, dChild)` also works for nested objects. Archi hides the
  line while nesting; if someone dissolves the nesting, it is there. Without this
  line the relationship is lost **without a trace** when rearranging.
- `$(anArray)` does **not** return a jArchi collection. Iterate arrays directly (`.length`/`[i]`)
  or distinguish by `typeof x.each === "function"`.

## Connection ends must match the relationship
`view.add(rel, srcDO, tgtDO)` checks the direction: `srcDO` must show the object of `rel.source`,
`tgtDO` that of `rel.target`. Otherwise:

```
ArchiScriptException: Invalid connection, source and target must match relationship source and target
```
So derive the ends **from the relationship**, not from the layout — as soon as a hierarchy is followed
*against* the relationship direction (children = sources of incoming relationships), parent and
child are exactly swapped:
```js
if (rel.source.id === childConcept.id) { view.add(rel, childDO, parentDO); }
else                                   { view.add(rel, parentDO, childDO); }
```
Occurred 2026-09-15 when building a nesting script for incoming relationships.

## Type conversion: `concept.type = "..."` — replaces the element, **new ID**
Verified 2026-09-21 on jArchi 1.12.0 / GraalVM, headless. The assignment operator works,
but does **not** convert in place: Archi creates a new object and assigns a **new ID**.

```js
var e = ...;                 // id-f66bc255...
e.type = "node";
// e now points to the NEW object: e.type === "node"
// BUT: e.id === "id-ba233b1f..."  -> the old ID can no longer be resolved in the model
```

| stays the same | changes |
|---|---|
| name, documentation, **all properties** (incl. own ID properties), relationships, view references | **the Archi ID** |

**Consequence:** everything that carries Archi IDs to the outside (export, reconciliation with other systems,
ID mappings) silently breaks on a conversion. Use an own
custom property (e.g. `Custom-ID`) as the stable key — it survives the conversion — and log
the ID change.

**The specialization is lost.** Verified: after `e.type = "node"`, `e.specialization` is empty.
This is not a bug but intentional — Archi's built-in *Set Concept Type* also deliberately does not copy the profile
(the profile type is tied to the concept class). Specialized elements need a **newly set** specialization
after the conversion (which must have been created beforehand for the new type with
`createSpecialization`).

**Difference from Archi's built-in *Set Concept Type* (since Archi 5.1):** if the type change would make
relationships invalid, **Archi** automatically degrades them to `association-relationship`, **jArchi**
aborts instead:
```
ArchiScriptException: Cannot set type to business-object because it will result in invalid relations
```
So the script variant is stricter. Check beforehand with `isAllowedRelationship(...)` (see below).

**Next to a Junction the class check is not enough, and a failure leaves an orphan** (verified 2026-10-14, jArchi
1.12.0, error-log "Validator oracle"). The pre-check (`isAllowedSetType`) compares classes only, but the conversion
then moves every relationship end with `setSource/setTarget`, which apply the full junction rules:
```
ArchiScriptException: Attempt to set source of AssignmentRelationship to business-role: Conv will create invalid relationship between business-role: Conv and junction: J
```
At that point the new element already exists: the model keeps the old element with its relationships **and** a new
element of the target type with the same name and no relationships. Catch the exception and delete that orphan.

## `$.model.isAllowedRelationship(relType, srcType, tgtType)` — takes type **strings**
Checks a relationship **without** creating it — ideal for pre-checks before a conversion:
```js
$.model.isAllowedRelationship("composition-relationship", "capability", "capability");       // true
$.model.isAllowedRelationship("triggering-relationship", "business-object", "business-actor"); // false
```
Pattern (from the community script pack): before `e.type = X`, check all incoming and outgoing relationships against
the **target type** and degrade invalid ones to `association-relationship` beforehand — otherwise
the API rejects them during the conversion.
