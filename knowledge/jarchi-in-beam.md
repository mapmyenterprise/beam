# jArchi scripts in Beam: API inventory, v1 subset, execution design, oracle plan

Goal: a `.ajs` script that works in Archi + jArchi works unchanged in Beam, run in the browser
against the open model. Real Archi (headless, `tools/run-jarchi.ps1`) is the oracle.

Reference: `sources/jarchi` = archi-scripting-plugin **v1.12.0**. Abbreviations:
`INIT` = `sources/jarchi/com.archimatetool.script/js/init.js`,
`JS` = `sources/jarchi/com.archimatetool.script/src/com/archimatetool/script`,
`DOM` = `JS/dom/model`, `MSG` = `DOM/messages.properties` (exact error texts).
Related: [archi-internals/jarchi-bridge.md](archi-internals/jarchi-bridge.md) (how proxies map onto
EMF and commands), [api-cheatsheet.md](api-cheatsheet.md), [jarchi-vs-javascript.md](jarchi-vs-javascript.md),
[engines-nashorn-vs-graal.md](engines-nashorn-vs-graal.md).

Status: design research (2026-10-14). Nothing here is implemented yet. Items marked **(oracle)**
are unverified engine behaviour that the test plan in section 4 has to settle before Beam copies it.

---

## 1. Inventory of the jArchi API surface (v1.12.0)

### 1.1 How a script is run

- `RunArchiScript.run()` (`JS/RunArchiScript.java` l.40–94): creates the engine, binds globals,
  `CommandHandler.init()`, runs, and in `finally` calls `CommandHandler.finalise()`. Script
  exceptions are caught and printed (`printException` l.120: `"Exited"` for `__EXIT__`, else
  `System.err.println(ex)` + 5 stack lines). **No rollback**: edits made before the error stay.
- `JSProvider.run()` (`JS/JSProvider.java` l.64–79): `engine.eval(init.js)`, then
  `engine.eval("load('<abs path>')")`. The script runs at **global scope** via `load()`.
- Engine (`JSProvider.createScriptEngine` l.82–115): Nashorn ES5/ES6 if the Nashorn bundle is
  installed and selected in preferences, else **GraalJS** with `polyglot.js.nashorn-compat=true`,
  `ecmascript-version=latest` (l.117–127). CommonJS `require` only if the "CommonJS" preference is
  on (l.130–138; `require` of local files was verified working on this machine, see
  jarchi-vs-javascript.md §6a).
- Every write goes through `CommandHandler.executeCommand` (`JS/commands/CommandHandler.java`):
  `canExecute()` (a set to the same value is skipped), `perform()` immediately, collect into one
  `NonNotifyingCompoundCommand` labelled **"Script"** (`JS/commands/messages.properties`) per
  model command stack; `finalise()` pushes it. Whole run = **one undo step per model**.

### 1.2 Globals

| Global | Source | Behaviour |
|---|---|---|
| `$` / `jArchi` | INIT l.1–6, l.41 | `jArchi(obj)`: `obj == selection` → `selection`; else `model.find(obj \|\| "")` |
| `$.model` (`jArchiModel`) | `DOM/Model.java` | `create(name)` l.49 (no command stack!), `load(path)` l.67 (throws `Could not load model at {0}`), `isModelLoaded`, `getLoadedModels` (GUI only), `isAllowedRelationship(rel, src, tgt)` l.129 (type strings; throws `Invalid type name.`), `renderViewAsBase64/ToFile/AsSVGString/ToSVG/ToPDF` l.151–298 |
| `$.fs` (`jArchiFS`) | `JS/dom/jarchi/FS.java` | **only** `writeFile(path, text[, encoding])`; `encoding "BASE64"` writes binary; creates parent dirs. (`deleteFile`, listed as "confirmed" in jarchi-vs-javascript.md/api-cheatsheet.md, does **not** exist in the 1.12.0 source: re-verify and fix those files.) |
| `$.process` | INIT l.12–24 | frozen `{engine, argv, platform, release:{archiName, archiVersion, jArchiName, jArchiVersion}}` |
| `$.child_process.exec(...)` | INIT l.26–39 | `Runtime.exec` |
| `model` | `DOM/CurrentModel.java` | GUI: model of active part; CLI: `--loadModel`. Any access when unset throws `Could not get the currently selected model. Select a model before running this script.` (l.65–72). Extra: `model.isSet()` (l.60) |
| `selection` | `DOM/Selection.java` | collection of proxies for the GUI selection (EditParts → diagram components); empty headless |
| `console` | `JS/dom/ui/Console.java` | `log(...objs)` (joined with `" "`, newline), `print(x)`, `println(x)`, `error(x)` (red), `clear()`, `setText(s)`, `show()`, `hide()`, `setTextColor(r,g,b)`, `setDefaultTextColor()`. `null` prints as `(null)`; a Java `Map` as `{k: v, …}`; otherwise `toString()` (l.107–124). **No `warn`/`info`/`debug`** (jarchi-vs-javascript.md says `warn` exists: wrong for 1.12.0) |
| `window` | INIT l.44–109 | `alert`, `confirm`, `prompt(msg, default)`, `promptOpenFile({title, filterExtensions, fileName})`, `promptOpenDirectory({title, filterPath})`, `promptSaveFile(...)`, `promptSelection(title, choices)` (all SWT dialogs on `shell`) |
| `exit()` / `quit()` | INIT l.114–120 | `throw "__EXIT__"` (a **string**; catchable) |
| `Browser` | `JS/dom/ui/Browser.java` | SWT browser window (GUI only) |
| constants | INIT l.125–220 | frozen `TEXT_ALIGNMENT`, `TEXT_POSITION`, `CONNECTION_TEXT_POSITION`, `CONNECTION_STYLE`, `LINE_STYLE`, `BORDER`, `GRADIENT`, `SHOW_ICON`, `IMAGE_SOURCE`, `IMAGE_POSITION`, `CONNECTION_ROUTER` |
| `__SCRIPTS_DIR__` | `RunArchiScript.defineGlobalVariables` l.99–109 | user scripts folder + separator; `workbench`, `workbenchwindow`, `shell` only in the GUI |
| `__FILE__`, `__DIR__`, `__LINE__`, `load()` | engine (Nashorn / Graal nashorn-compat) | `__DIR__` ends with a separator; `load()` evaluates in **global** scope (api-cheatsheet "`load()` and scope") |
| `Java`, `java.*`, `Packages` | engine | host interop (`Java.type`, `Java.from/to`, …) |

### 1.3 Selectors (`DOM/SelectorFilterFactory.java` `getFilter` l.50–139)

| Selector | Matches |
|---|---|
| `""` / `null` | nothing (filter is `null` → empty collection) |
| `*` | concepts, views (`IDiagramModel`), folders (l.56) |
| `concept` / `element` / `relationship` (alias `relation`) | object whose **referenced** object is such a concept, i.e. diagram objects/connections match too (l.63–81) |
| `view` | `IDiagramModel` (ArchiMate, sketch, canvas) |
| `#id` | object whose **own** id equals; **unique**: first match only (l.91–103) |
| `.name` | `INameable` with exactly that name (diagram objects delegate `getName` to their concept) |
| `type.name` | referenced object of that type and name, e.g. `business-actor.Customer` (l.113–127) |
| any other string | kebab type of the referenced object, e.g. `business-actor`, `folder`, `archimate-diagram-model`, `diagram-model-note`, `diagram-model-group`, `diagram-model-reference`, `diagram-model-connection`, `sketch-model`, `canvas-model`; legend notes only match `diagram-model-legend` (l.130–138) |

Type names: `ModelUtil.getKebabCase` = regex `([a-z])([A-Z]+)` → `$1-$2`, lower-cased;
`getCamelCase` splits on `-` and capitalises (`DOM/ModelUtil.java`).

**Scope of `find`** (important and asymmetric):
- `model.find(sel)` / `$(sel)` (`DOM/ArchimateModelProxy.java` l.344–352): all descendants, then
  **additionally filtered by `*`** unless the selector starts with `#` or is `*`. So
  `$("business-actor")` returns concepts only, `$("diagram-model-note")` is **empty**, but
  `$("#<diagram object id>")` finds the diagram object.
- `$(proxy)` = `model.find(EObjectProxy)` → a 1-element collection (l.339). `$(m).find(sel)` is the
  **collection** `find`, which does not apply the `*` filter → includes diagram objects and
  connections (the trap documented in api-cheatsheet).
- Descendants = `eAllContents()` pre-order, keeping only objects that have a proxy
  (`EObjectProxy.find` l.164; factory `EObjectProxy.get` l.57–78: model, element, relationship,
  ArchiMate/sketch/canvas view, legend, note, group, view reference, other diagram object,
  connection, folder; properties/bounds/profiles are skipped). Overrides: diagram object
  `find()` keeps only ArchiMate **element** figures (`DiagramModelObjectProxy.find`, l.212);
  connection `find()` is empty.
- `eAllContents` order = the order Archi serialises: in a folder **sub-folders before elements**;
  in a diagram object `sourceConnection`s before nested `child`ren (ecore feature order,
  `archimate.ecore` `Folder` / `DiagramModelArchimateObject` supertypes).

### 1.4 Collection methods (`DOM/EObjectProxyCollection.java`, a `java.util.ArrayList`)

| Method | Line | Semantics to copy |
|---|---|---|
| `first()` | 29 | `null` if empty |
| `is(sel)` | 39 | `!filter(sel).isEmpty()` |
| `delete()` | 46 | `delete()` on each; returns `this` |
| `find()` / `find(sel)` | 57 / 78 | union of each member's descendants, de-duplicated, in order; then `filter(sel)` |
| `filter(sel)` | 87 | unknown selector → empty; `#id` stops at first match; dedup |
| `filter(fn)` | 118 | `Predicate`; **GraalJS: callback must return a real boolean** (ClassCastException otherwise, engines-nashorn-vs-graal.md) |
| `has(sel)` | 143 | members whose descendants match |
| `not(sel)` | 157 | new collection without matches (unknown selector → **empty**) |
| `not(coll)` | 182 | **mutates `this`** (`removeAll`) and returns it |
| `children()` / `children(sel)` | 191 / 211 | union of members' children (see 1.6), dedup |
| `parent()` / `parent(sel)` | 218 / 230 | each member's parent, **no dedup** |
| `parents()` / `parents(sel)` | 234 / 247 | ancestor chain up to (excluding) the model, per member, **no dedup across members** |
| `prop()` / `prop(k)` / `prop(k, true)` | 255–280 | of the **first** member (`null` if empty) |
| `prop(k, v[, dup])` / `removeProp(k[, v])` | 289–337 | on every member; returns `this` |
| `attr(name)` / `attr(name, v)` | 339 / 343 | first member / every member; attribute names below |
| `each(fn)` | 357 | `Consumer`: **one argument only**, return value ignored (no `break` by `return false`) |
| `add(sel)` | 367 | `first().getModel().find(sel)` appended; empty collection → no-op |
| `add(coll)` | 382 | **mutates `this`**, appends (dedup only within the argument), returns `this` |
| `add(proxy)` | ArrayList | `ArrayList.add(E)`: mutates, **returns `true`**, no dedup |
| `ends/sourceEnds/targetEnds([sel])` | 398–488 | relationship (or connection) ends, dedup |
| `objectRefs/viewRefs([sel])` | 494–540 | concatenation over members, no dedup across members |
| `rels/inRels/outRels([sel])` | 547–622 | concatenation (`rels` = out then in per member), **no dedup**: a self-loop or a relationship between two members appears twice |
| `size()`, `get(i)`, `isEmpty()`, `contains`, `indexOf`, `remove`, `clear`, `clone()`, `length`, `[i]` | ArrayList / Graal | Graal exposes the list as array-like |

### 1.5 Proxy properties (bean getters/setters; `obj.x` ≡ `getX()`/`setX(v)`, `isX()` for booleans)

All proxies (`DOM/EObjectProxy.java`): `id` (l.113), `name` (l.117/121), `documentation` (l.128/133,
reads/writes the **referenced concept** for diagram components), `type` (l.143, kebab of the
referenced object), `model` (l.100), `labelExpression` / `labelValue` (l.422–446), `prop…`,
`removeProp…`, `delete()`, `toString()` = `"<type>: <name>"` (l.520). Unknown property → reads
`undefined`, write is a silent no-op (api-cheatsheet: `lineStyle` on connections).
Methods like `children()`, `parent()`, `find()`, `outRels()` are **protected** on proxies, i.e. only
reachable through a collection (`$(o).children()`); `model.find(...)` is public.

| Proxy (file) | Extra members |
|---|---|
| model `ArchimateModelProxy.java` | `purpose` (=`documentation`, l.56–75), `path` (l.150), `save([path])` l.85/102, `merge(...)` l.117–141, `createElement(type, name[, folder])` l.157/164, `createRelationship(type, name, src, tgt[, folder])` l.171/178, `createArchimateView/createSketchView/createCanvasView(name[, folder])` l.185–222, `createSpecialization(name, type[, image])` l.228, `createImage(path)` l.242, `specializations` l.250, `findSpecialization(name, type)` l.263, `openInUI()`, `setAsCurrent()` l.321, `copy()`, `find(...)`; children = top folders (l.307). **No `model.createFolder`** |
| concept `ArchimateConceptProxy.java` | `concept` (= self, l.41), `specialization` (l.131/136), `type = x` (l.51, subclasses), `delete()` l.109 |
| element `ArchimateElementProxy.java` | `type = x` (replaces the element, new id, l.46), `merge(other)` l.113, `junctionType` (`"and"`/`"or"`, l.151/159), `duplicate([folder])` l.176/183 |
| relationship `ArchimateRelationshipProxy.java` | `source`/`target` get/set (l.51–194), `type = x` l.202, `merge` l.274, `accessType` (`write/read/access/readwrite`, l.320), `influenceStrength` l.343, `associationDirected` l.359, `delete()` l.420 |
| folder `FolderProxy.java` | `createFolder(name)` l.61, `add(concept\|view\|folder)` l.72–99 (moves), `delete()` (user folders only) l.102, `name =` only on user folders l.47 |
| view `DiagramModelProxy.java` | `add(dmo, x, y)` (reparent) l.42, `createObject(type, x, y, w, h[, autoNest])` l.50/57, `createViewReference(view, x, y, w, h[, autoNest])` l.64/71, `createConnection(a, b)` l.78, `openInUI()`, `connectionRouter` l.98, `duplicate([folder])` l.194, `delete()` l.170 |
| ArchiMate view `ArchimateDiagramModelProxy.java` | `add(element, x, y, w, h[, autoNest])` l.36/43, `add(relationship, srcDmo, tgtDmo)` l.50, `viewpoint` ({id, name} / set by id) l.72/82, `isAllowedConceptForViewpoint(type)` l.88 |
| diagram component `DiagramModelComponentProxy.java` | `view` l.46, `concept` l.53, `specialization` (delegates) l.73/81, `fontColor` (default `#000000`) l.119, `fontName`, `fontSize`, `fontStyle` (`normal`/`bold`/`italic`/`bolditalic`) l.132–189, `lineColor` l.191, `lineWidth` (clamped 1..3, only if the figure exposes it) l.208 |
| diagram object `DiagramModelObjectProxy.java` | `bounds` ({x,y,width,height} snapshot; partial maps allowed, non-numbers ignored) l.108/120, `add/createObject/createViewReference` (container only, else `Cannot add to non-container object`) l.56–95, z-order `sendToBack/sendBackward/bringToFront/bringForward`, `index` l.136–190, `fillColor` (default colour when unset) l.218, `iconColor`, `opacity`, `outlineOpacity` (clamped 0..255), `gradient`, `figureType` (0/1, only types with an alternate figure), `textAlignment` (1/2/4 else throws), `textPosition`, `showIcon`, `imageSource`, `imagePosition`, `image`, `deriveLineColor`, `lineStyle`, `delete([deleteChildren=true])` l.589/597 |
| note / group / legend / view reference | `text`, `borderType` (`DiagramModelNoteProxy.java`, `DiagramModelGroupProxy.java`), legend `options` (`DiagramModelLegendProxy.java`), `refView` (`DiagramModelReferenceProxy.java`) |
| connection `DiagramModelConnectionProxy.java` | `source`/`target` (diagram components) l.49/54, `labelVisible` l.58, `textPosition` (clamped 0..2) l.67, `style` (plain connections only) l.82, `relativeBendpoints`, `addRelativeBendpoint(bp, i)`, `setRelativeBendpoint(bp, i)`, `deleteBendpoint(i)`, `deleteAllBendpoints()` l.102–182, `textAlignment`, `delete()` l.305 |
| specialization `ProfileProxy.java` | `name`, `type`, `image`, `delete()` |

`attr(name)` names (`DOM/IModelConstants.java`) are **kebab** for some: `access-type`,
`influence-strength`, `association-directed`, `junction-type`, `label-expression`, `label-value`;
camel for style ones (`fillColor`, `fontSize`, …). The `attr` switch statements fall through on a
type mismatch (e.g. `attr("name", 3)` is a silent no-op).

### 1.6 `children()` / `parent()` per proxy

| Proxy | `children()` | `parent()` |
|---|---|---|
| model | top-level folders | `null` |
| folder | sub-folders, then elements/views (l.32–44) | container (folder or model) |
| view | immediate diagram objects **plus all connections of the whole view** (l.118–139) | folder |
| diagram object | nested objects (l.199) | parent object or view |
| concept, connection | empty | folder / source object |

### 1.7 Creation, deletion, errors (exact semantics to copy)

`DOM/ModelFactory.java`:
- `createElement` l.70: `type` → CamelCase must be an `ArchimateElement` subclass, else
  `Could not create element of type: {type}`. Name `null` → `""`. Folder `null` **or of the wrong
  kind → silently the default folder** (`isCorrectFolderForObject` accepts the top folder or any
  descendant). Appended at the end of the folder.
- `createRelationship` l.96: type must be a relationship class, else `Could not create relationship of type: {type}`;
  then `ArchimateModelUtils.isValidRelationship(source, target, eClass)` (concept level, incl.
  junction rules, relationship-rules.md), else `Invalid relationship of type {type}`. Then
  `relationship.connect(src, tgt)` and add to folder. New access relationships have `accessType`
  = EMF default 0 = **write** (metamodel.md).
- `createFolder` l.127: new USER folder appended to `getFolders()`.
- `addObject`/`addFolder` l.152/194: moves; wrong folder → `Incorrect folder type`;
  `Incorrect folder type or target folder is a descendant or parent of this folder`.
- `createView` l.234: wrong folder → default `Views` folder.
- `addArchimateDiagramObject` l.290: view must be ArchiMate (`Cannot add an ArchiMate element to a non-ArchiMate View`);
  the object comes from `ArchimateDiagramModelFactory.createDiagramModelArchimateObject` (figure
  type, text position/alignment, colours, gradient from **preferences**); `createBounds` l.584:
  `-1` → provider default size, `<= 0` → `Width or height cannot be zero or less`. `autoNest`
  picks the last (deepest) container in `eAllContents` order whose absolute bounds contain the new
  bounds (`ModelUtil.getNestedParentAndBounds`). **No ARM**: no relationships are created.
- `addArchimateDiagramConnection` l.427: same view (`Components must share the same parent view`),
  ends must show `rel.source`/`rel.target` (`Invalid connection, source and target must match relationship source and target`);
  also `Invalid connection because source or target is not an ArchiMate object`,
  `Source/Target diagram component is not a child of this diagram`.
- `createDiagramObject(type)` l.350: `"note"`/`diagram-model-note`, `diagram-model-legend`
  (ArchiMate views only), `"group"`/`diagram-model-group` (not canvas), else `Unsupported type`.
- `createProfile` l.511–557: empty name → `Name of Specialization cannot be empty`; existing
  name+type → `The specialization '{0}' already exists for concept type '{1}'` (CamelCase type).
- `checkComponentsInSameModel` → `Components belong to different models!`.
- Specialization set (`ArchimateConceptProxy` l.136): `""` → `Specialization name must not be empty`;
  unknown → `The specialization '{0}' doesn't exist for concept type '{1}'. Create it first.`;
  `null` clears.
- `rel.source = x` (l.64): validity check (`Attempt to set source of {0} to {1} will create invalid relationship between {1} and {2}`),
  then in every view each connection of the relationship is reconnected to the **first** diagram
  object of the new source in that view, or **deleted** if there is none.

Deletion (cascade inside the proxies, see jarchi-bridge.md §4.3): concept → its diagram objects,
then `inRels` then `outRels` recursively, then the concept (`ArchimateConceptProxy.delete` l.109);
diagram object → attached connections, children (or reparent with `delete(false)`, coordinates
shifted by the parent's x/y), then the object; connection → connections on it, then itself;
view → view references to it, its objects, itself; folder → user folders only, children first.
`delete()` on the model throws `delete() is not implemented for {0}` (`EObjectProxy` l.155).

Saving (`ArchimateModelProxy.save` l.85–111): `save(path)` sets the file then `save()`; `save()`
with no file is a silent no-op; sets the model version, runs `ModelChecker.checkAll()` (fails with
`IOException "Model has lost integrity. Check console for details."`), writes an archive only if
the model has images.

### 1.8 Ordering that is *not* deterministic in Archi

`DiagramModelUtils.findDiagramModelObjectsForElementByIterator` /
`…ConnectionsForRelationByIterator` (`sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/model/DiagramModelUtils.java`
l.129–153) and `findReferencedDiagramsForArchimateConcept` (l.51–60) collect into a `HashSet`
(identity hash codes). So **`objectRefs()` order within one view, `viewRefs()` order, and the
"first diagram object" chosen by `rel.source = x` are unspecified** when an element appears more
than once. Beam uses document order; oracle tests must sort or use single occurrences.
`objectRefs()` iterates views in `getDiagramModels()` order = `eAllContents` of the Views folder
(`ArchimateModel.java` l.417).

`inRels()`/`outRels()` return `getTargetRelationships()`/`getSourceRelationships()`
(`ArchimateConceptProxy` l.69–83): EMF inverse lists in **connect order**, i.e. document order
after load, new relationships appended, a reconnected relationship appended to its new end's list.
This can differ from document order (e.g. a relationship created into a user sub-folder, which
serialises before the folder's elements).

---

### Beam's own addition

`beam.query(text)` (story 23.2, `web/src/jarchi/runtime.ts`, reference: `docs/query-language.md`) runs a graph query on the
model as the script has changed it so far. It is not in jArchi: a script that also has to run in Archi asks
`typeof beam !== "undefined"` first. Nothing else is on `beam`, and nothing of Beam's is on `$`, `model` or the objects.

---

## 2. Recommended v1 subset for Beam

Criterion: what generating, reporting and bulk-edit scripts use. Usage count over this repo's
`.ajs` files and `knowledge/patterns.md`: `add` 44, `find` 28, `each` 28, `prop` 26,
`createElement` 23, `size` 22, `target`/`source` 30, `createRelationship` 17, `concept` 16,
`save` 12, `specialization` 9, `first` 9, `filter` 9, `children` 7, `documentation` 6,
`delete` 6, `createArchimateView` 6, `outRels` 5, `load` 5, `fillColor` 5, `bounds` 5.

### 2.1 Beam's core today (what exists)

`crates/archimate-core/src/edit.rs`: `Editor` with transactions of invertible `Op`s
(`InsertItem`, `RemoveItem`, `InsertObject`, `RemoveObject`, `MoveObject`, `InsertConnection`,
`RemoveConnection`, `SetBounds`, `SetName`, `SetDocumentation`, `SetProperties`, `SetPurpose`,
`SetBendpoints`, `SetAttr`), id generator `IdGen` (Archi-style ids), commands `create_element`
(always also places on a view), `add_to_view` (with ARM), `nest`, `create_connection`
(relationship + connection), `set_bounds`, `rename`, `set_documentation`, `set_purpose`,
property commands, bendpoint commands, `set_appearance` (fillColor/lineColor/fontColor/textAlignment/textPosition/type),
`delete_from_view`, `delete_from_model` (Archi cascade). `rules.rs`: `Rules::check` (concept-level
validity incl. junctions), `is_allowed` (type level). `catalog.rs`: element types, default folder,
default size. `query.rs`: `common`, `inspect`, `search`, `property_keys`.
Gaps: lookups are linear scans; no folder ops, no profiles, no relationship re-ends, no
note/group creation, sketch/canvas views are opaque `Item::Other`.

### 2.2 Priority A (v1 must-have)

| API | Beam mapping | Semantics to copy |
|---|---|---|
| `$`, `jArchi`, `model.find`, `$(proxy)`, selectors of 1.3 | new `script::select` in core (port of `SelectorFilterFactory` + `EObjectProxy.find` over a document-order walk) | the `*` post-filter of `model.find`, `#id` uniqueness, referenced-type matching, legend special case, empty selector → empty |
| collection: `size/length/[i]/get/first/each/filter(sel\|fn)/find/children/parent/parents/not/is/has/add/attr/prop/removeProp/delete/rels/inRels/outRels/sourceEnds/targetEnds/ends/objectRefs/viewRefs` | TS class (section 3.4) + id lists from WASM | exact dedup / no-dedup rules and mutation of `add(coll)`/`not(coll)`/`add(proxy)` (1.4); `each` passes one argument |
| `id`, `name`, `type`, `documentation`, `concept`, `toString` | read: new indexed query; write: `Op::SetName`, `Op::SetDocumentation` (exist) | name/documentation read `""` when unset (EMF `defaultValueLiteral=""`, `archimate.ecore` l.59–72); diagram objects read/write the concept's name/documentation |
| `prop()`, `prop(k)`, `prop(k,true)`, `prop(k,v)`, `prop(k,v,true)`, `removeProp(k[,v])` | `Op::SetProperties` (exists) | keys distinct in order; `prop(k)` → first value or `null`; `prop(k,v)` updates **every** entry with key `k`, else appends; `null` key/value → no-op; `""` key allowed; diagram objects act on the concept |
| `model.createElement(type, name[, folder])` | **new** `Editor::create_concept` (only `Op::InsertItem`, no view) | error texts of 1.7; wrong folder → default folder |
| `model.createRelationship(type, name, src, tgt[, folder])` | **new** `Editor::create_relationship` using `Rules::check` | `Invalid relationship of type X` / `Could not create relationship of type: X`; `accessType` default 0 |
| `rel.source`, `rel.target` (read), `inRels/outRels/rels` | **new** adjacency index (connect order, 1.8) | |
| `objectRefs()`, `viewRefs()` | index: concept → diagram components in document order | document order; dedup views in `viewRefs` (Archi uses a Set) |
| `model.createArchimateView(name[, folder])` | **new** `create_view` (`Op::InsertItem` of `Item::Diagram`) | wrong folder → Views folder |
| `view.add(element, x, y, w, h[, autoNest])`, `dmo.add(element, …)` | `Op::InsertObject` (exists) + **Archi factory defaults**; no ARM | `-1` → `catalog::default_size`; `<= 0` throws; container check; `autoNest` = deepest container containing the bounds |
| `view.add(rel, srcDmo, tgtDmo)` | `Op::InsertConnection` (exists) | ends must match the relationship's ends (message in 1.7) |
| `folder.createFolder(name)`, `folder.add(x)` | **new** `Op::InsertFolder` / `RemoveFolder` / `MoveItem` | `isCorrectFolderForObject`, `canAddFolder` rules |
| `bounds` (get/set), `fillColor`, `lineColor`, `fontColor`, `textAlignment`, `textPosition`, `figureType` | `Op::SetBounds`, `Op::SetAttr` (exist) | partial bounds maps; colour validation (`Color value of {0} is incorrect`); getters return defaults when unset (`fillColor` → default fill colour of the type) |
| `delete()` (concept, relationship, diagram object, connection, view, folder) | `delete_from_model` / `delete_from_view` + **new** view/folder deletion | cascade order of 1.7; one call = one atomic Beam command |
| `model.save([path])`, `model.path`, `model.name`, `model.purpose` | Beam save path / download (3.6) | `save()` without a file is a no-op |
| `$.model.isAllowedRelationship(rel, src, tgt)` | `rules::is_allowed` | `Invalid type name.` for unknown types |
| `console.*` (1.2), `exit()`, `quit()`, `__DIR__`, `__FILE__`, `__SCRIPTS_DIR__`, `load()` | script host (3.5) | `"__EXIT__"` string thrown; `(null)` printing |
| constants (`TEXT_ALIGNMENT`, …) | copy INIT l.125–220 verbatim | frozen objects |
| `selection` | Beam's current selection at start (tree or canvas) | proxies of diagram components or concepts |

### 2.3 Priority B (v1.x)

`model.createSpecialization`, `specialization` get/set, `findSpecialization`, `specializations`
(needs typed profiles in the core: `Op::InsertProfile`, profile ref in `extra_attrs` `profiles`);
`rel.source = x` / `rel.target = x` with view reconnection (**new** `Op::SetEnds`,
`Op::Reconnect`); `view.createObject("note"|"group", …)`, `note.text`, `borderType`
(factory defaults: group name "Group", note text alignment etc., read them off fixture XML);
`createViewReference`; `fontName/fontSize/fontStyle`, `lineWidth`, `opacity`, `outlineOpacity`,
`gradient`, `iconColor`, `labelExpression`; connection `labelVisible`, `relativeBendpoints`,
`addRelativeBendpoint`, `deleteAllBendpoints` (`Op::SetBendpoints` exists); z-order;
`dmo.delete(false)`; `view.add(dmo, x, y)` reparent (`Op::MoveObject` exists, no ARM);
`$.model.create(name)` + `setAsCurrent()`; `$.fs.writeFile` (download); `accessType`,
`influenceStrength`, `associationDirected`, `junctionType`; `require()` for local files.

### 2.4 Priority C / reject

- `concept.type = x`, `merge`, `duplicate`, `model.merge`: later (each needs its own oracle).
- `$.model.load(path)`: only against the virtual file system of 3.5; `openInUI()` later.
- `renderViewAs*` / `renderViewTo*`: later, via Beam's SVG renderer (not pixel-identical to Archi).
- `window.*`: v1 `alert` → console line, `confirm`/`prompt`/`prompt*` → clear error; v2 real dialogs (3.3).
- `Java.type`, `java.*`, `Packages`, `JavaImporter`, `$.child_process`, `Browser`, `shell`,
  `workbench*`: reject with a clear error (3.7).
- Sketch / canvas views: listed by `find` with `id`/`name`/`type`/`prop`; editing their content
  throws `not supported in Beam yet` until the core models them.

---

## 3. Execution design

### 3.1 Where the script runs: a dedicated Web Worker

Recommendation: **one Web Worker per run**, with its own WASM instance and a copy of the model.

- The main thread sends `{xml: model.toXml(), seed, selectionIds, files, entry}`. The worker
  builds an `Editor` (via a new wasm `ScriptHost`) and runs the script **synchronously**, which
  matches jArchi (no event loop, no async).
- Stop / timeout = `worker.terminate()`. Nothing reaches the open model, so an infinite loop can
  never hang or corrupt the UI. The main thread shows "Running…  [Stop]" and blocks editing
  meanwhile (the model must not change under the script).
- When the script ends (normally, by `exit()`, or with an error), the worker returns the final
  model; the main thread applies it as **one transaction labelled "Script"**
  (**new** `Op::ReplaceModel { model }`, inverse = the old model). If nothing changed, no
  transaction. This reproduces jArchi exactly: one undo step, and **partial edits kept on error**.
  Later optimisation: ship the forward op log instead of the whole model (needs `serde` on `Op`).
- Same-thread execution was considered and rejected: simplest proxy calls, but no way to stop a
  runaway loop and a crash leaves the shared editor half-modified mid-transaction.

### 3.2 Proxies and WASM calls

- New `crates/archimate-core/src/script.rs` (pure Rust, `cargo test`-able): a `ScriptSession`
  owning the `Editor` in **batch mode** plus indexes rebuilt lazily after each write:
  `id → location`, adjacency lists in connect order (1.8), concept → diagram components,
  diagram → references. Without the index every `name` read is a linear scan (O(n²) scripts).
- Batch mode in `Editor`: `begin_batch(label)` / `end_batch()`. Inside a batch every command is
  still atomic (validated and rolled back alone if it fails, like `canExecute`), but its inverses
  are appended to the open batch instead of a new undo entry. A failing command throws to the
  script and leaves earlier commands applied.
- `crates/archimate-wasm` gets a `ScriptHost` with **narrow, id-based** calls returning strings,
  numbers, or `Vec<String>` id lists: `get(id, attr)`, `set(id, attr, value)`,
  `find(scope_ids, selector, model_scope)`, `children(id)`, `parent(id)`, `rels(id, dir)`,
  `object_refs(id)`, `view_refs(id)`, `props(id)`, `set_prop(...)`, `create_*`, `delete(id)`.
  Selector filtering runs in Rust, so `$("element")` crosses the boundary once.
- JS side (`web/src/script/`): one proxy class per Archi proxy class (model, element,
  relationship, folder, ArchiMate view, diagram object, note, group, legend, reference,
  connection, profile), with accessor properties on the prototype (`name`, `bounds`, …) **and**
  the Java-style methods (`getName()`, `setName(v)` returning the proxy). Instances hold only
  `{host, id, kind}`, are cached per id (identity map) and `Object.preventExtensions`'d, so an
  unknown property write is silently ignored in sloppy mode, as in Graal. Element `type = x`
  (later) must re-point the cached proxy to the new id.
- Errors thrown by host calls become an `ArchiScriptException` (subclass of `Error`) carrying
  Archi's message text from `MSG`. What `String(e)` / `e.message` look like in Graal is
  **(oracle)**; copy that.
- Typed setters emulate Graal host conversion: `String` parameters accept strings and `null`,
  numbers throw (known: `prop("k", 3)` fails); `int` parameters accept integral numbers only;
  `boolean` parameters booleans only. Exact behaviour for fractional numbers / numeric strings
  **(oracle)**.
- `filter(fn)`: a non-boolean return throws a `TypeError` naming the jArchi rule (GraalJS
  ClassCastException). Rationale: Beam is also where scripts get developed, and they must keep
  running in Archi.

### 3.3 Globals and the script environment

- Run the entry file with **indirect eval** at worker global scope
  (`(0, eval)(src + "\n//# sourceURL=" + path)`), sloppy mode, so top-level `var`/`function`
  become globals as with `engine.eval(load(...))`. Before that, evaluate a Beam `init.js`
  equivalent defining `jArchi`, `$`, `exit`, `quit`, `window`, constants (copied from INIT).
- Remove or shadow worker capabilities a jArchi script does not have and that could leak data:
  `fetch`, `XMLHttpRequest`, `WebSocket`, `importScripts`, `indexedDB`, `caches`, `postMessage`
  (the host keeps private references). Define `window` as the jArchi object, not the browser one.
- `$.process.engine`: report Graal's engine class name (Beam emulates GraalJS semantics), plus
  `$.process.beam = true`; `platform` = `"web"`, `argv` = `[]`.
- `window.alert(msg)` → console line in v1. v2: real dialogs, using `SharedArrayBuffer` +
  `Atomics.wait` so the worker blocks while the main thread shows the dialog (needs
  cross-origin isolation headers, COOP/COEP, in `vite.config` and hosting).
- `selection`: proxies for the ids selected in the model tree or on the canvas when the run
  started; `$(selection)` returns it as is (INIT l.2).
- `model`: the open model. With no model open, any member access throws the `CurrentModel_0`
  text. `model.isSet()` works.

### 3.4 Collections

`class Collection extends Array` with `static get [Symbol.species]() { return Array; }`, so
inherited `map`/`slice` return plain arrays, while jArchi's own `filter`, `find`, `add`, `not`,
`is`, `has`, `children`, … **override** the `Array.prototype` ones (Java members win in Graal
too). Also `size()`, `get(i)`, `isEmpty()`, `contains`, `clone()`. `Array.prototype` extras
(`forEach`, `some`, `map`) are a superset of Archi (whether Graal exposes them on a Java list is
**(oracle)**; if not, a later "portability lint" can warn).

### 3.5 Files: `load()`, `require()`, `__DIR__`, `__FILE__`, `__SCRIPTS_DIR__`

- Beam has a **scripts folder**: a directory picked with the File System Access API
  (`showDirectoryPicker`, handle kept in IndexedDB) or a set of dropped files. Before a run the
  main thread reads all text files under it (`.ajs`, `.js`, `.json`, `.csv`, `.txt`, size cap)
  into a map `virtualPath → text` and sends it to the worker, so `load()` can stay synchronous.
- Virtual paths are POSIX-style under a root such as `/scripts/`. `__SCRIPTS_DIR__ = "/scripts/"`,
  `__FILE__` = the running file, `__DIR__` = its directory **with trailing `/`**. Each `load()`ed
  file gets its own `__FILE__`/`__DIR__` while it runs (save and restore around the eval).
- `load(path)`: absolute virtual path or relative to the **calling file's** `__DIR__` (Graal
  resolves relative to the process cwd, which in practice is why scripts always write
  `__DIR__ + "x.js"`; resolving against `__DIR__` is a superset). Windows paths
  (`C:\...\scripts\x.js`) that point inside the scripts folder are mapped by suffix match.
  Unknown file → error `Could not load <path>`. Evaluated with indirect eval → global scope.
- `require("./mod")`: CommonJS wrapper over the same map (`module.exports`), relative paths only.
- `model.save(path)`, `$.fs.writeFile(path, text[, "BASE64"])`: the worker serialises at that
  moment and posts `{path, bytes}`; the main thread writes into the scripts folder if the path is
  inside it and permission is granted, else offers a download named after the basename.
  `model.save()` on the open model = Beam's normal Save after the run is applied.

### 3.6 Console capture

`console` is a host object whose methods post `{level, text}` messages immediately (the main
thread receives them while the worker keeps running, so long scripts show progress). Formatting
copies `Console.java` l.67–124: `log(a, b)` joined with `" "`, `null` → `(null)`, proxies via
`toString()` (`"business-actor: Name"`). Formatting of JS objects/arrays/`undefined` is
**(oracle)**. Uncaught errors print like Archi: the message plus the script stack (file:line),
in red; `"__EXIT__"` prints `Exited`. `console.clear()`/`setText`/`setTextColor` act on Beam's
console panel; `show`/`hide` open/close it.

### 3.7 Nashorn / GraalJS differences: emulate or reject

| Feature | Beam |
|---|---|
| Modern ES (let/const/arrow/classes/template strings) | native (GraalJS behaviour) |
| `for each (x in o)`, `JavaImporter`, `__noSuchProperty__`, `Java.from/to` | syntax/reference error with a hint "Nashorn-only, not supported" (the browser rejects `for each` as a SyntaxError anyway) |
| `with` | works in sloppy mode, like Graal |
| `print(...)` | alias of `console.log` |
| `Java.type(name)`, `java.*`, `Packages.*` | `Java` object whose `type()` throws `Java.type('<name>') is not available in Beam (browser): Java interop is not supported`; `java`/`Packages` are proxies throwing the same on access. Scripts that probe with `try { Java.type(...) } catch` keep working |
| `throw` of a non-Error / uncaught errors | printed; edits kept; one undo step (as Archi) |
| `filter(fn)` truthy return, `prop(k, number)` | throw (Graal behaviour, see 3.2) |
| Proxy identity (`a === b` for the same concept fetched twice) | `true` in Beam (cached), `false` in Graal: harmless superset |

---

## 4. Oracle test plan

### 4.1 Mechanics

- Scripts live in `tests/jarchi-oracle/*.ajs`, run with the fixture as current model:
  `tools/run-jarchi.ps1 -Script tests/jarchi-oracle/<name>.ajs -Model tests/fixtures/basic.archimate`.
- Each script prints result lines prefixed `OUT|` (Archi's stdout has log noise; the harness keeps
  only `OUT|` lines) and, if it edits, ends with
  `model.save(__DIR__ + "../models/jarchi-<name>.archimate")` (`tests/models/` is the gitignored sandbox).
  A small `tests/build-jarchi-oracle.ps1` runs all scripts and copies the results to the committed
  expectations `tests/fixtures/jarchi/<name>.archimate` and `<name>.out.txt`.
- Beam side: the script runtime is a plain TS module (the worker is only a wrapper), so a Node
  test (vitest, wasm-pack `--target nodejs` build) runs each script against `basic.archimate`
  with `__DIR__` = `tests/jarchi-oracle/`, captures `OUT|` lines and the saved XML, and compares.
  One Playwright test runs a script through the real worker and the UI (console panel, undo).
- **XML comparison**: parse both, sort attributes, compare trees (as `crates/archimate-core/tests/*_oracle.rs`).
  **Id normalisation**: collect the ids not present in `basic.archimate`, in order of first
  appearance in each serialised file, and map Beam's onto Archi's by position (the `new_ids` /
  `assert_same_xml` helper in `crates/archimate-core/tests/nest_oracle.rs`). This also covers
  references (`source`, `targetConnections`, `profiles`). For `$.model.create()` models every id
  is new, so the whole file is mapped. Apply the same id map to the `OUT|` lines; scripts should
  print names, not new ids, anyway.
- Avoid Archi's non-determinism (1.8): no element shown twice in one view when testing
  `objectRefs` order or `rel.source = x`; sort `viewRefs` output by name.
- Archi preference-dependent defaults (figure type, colours, gradient) are those of the oracle
  workspace; keep it at defaults.

### 4.2 Test scripts

All are headless-safe, engine-portable (no `for each`, no `with`), use only `OUT|` output, and
write only to `tests/models/`.

**`select.ajs`**: selectors and traversal, read only.
```js
function out(s) { console.log("OUT|" + s); }
function names(c) { var a = []; c.each(function (o) { a.push(o.type + ":" + o.name); }); return a.join(","); }
out("element " + $("element").size());
out("relationship " + $("relationship").size() + " concept " + $("concept").size());
out("view " + $("view").size() + " folder " + $("folder").size() + " star " + $("*").size());
out("model.find.element " + $(model).find("element").size());          // includes diagram objects
out("note via $ " + $("diagram-model-note").size() + " via find " + $(model).find("diagram-model-note").size());
out("byName " + names($(".Customer")));
out("typeName " + names($("business-actor.Customer")));
out("byId " + names($("#id-50a15649314e4be7a303cc1c540020ab")));
out("byDmoId " + $("#id-84ad6d43d1074faebf554f76ee53059c").first().type);
out("empty " + $("").size() + " unknown " + $("no-such-type").size());
out("order " + names($("element")));
var po = $(".Place Order").first();
out("out " + names($(po).outRels()) + " in " + names($(po).inRels()));
out("rels " + $(po).rels().size() + " ends " + names($(po).outRels().targetEnds()));
out("two-member rels " + $(".Customer").add($(".Buyer")).rels().size());   // shared rel counted twice
out("objectRefs " + $(po).objectRefs().size() + " viewRefs " + names($(po).viewRefs()));
out("folder children " + names($("folder").filter(".Business").children()));
out("view children " + $(".Main View").children().size());               // objects + all connections
out("dmo find " + $(".Main View").find().size() + "/" + $(".Main View").find("element").size());
var shopDmo = $(".Shop App").objectRefs().first();                       // nested in App Server
out("parent " + names($(po).parent()) + " parents " + names($(shopDmo).parents()));
out("filter fn " + $("element").filter(function (e) { return e.name.indexOf("Order") >= 0; }).size());
out("not " + $("element").not("business-actor").size() + " is " + $("element").is("junction") + " has " + $("folder").has("junction").size());
var c = $(".Customer"); var r = c.add($(".Buyer")); out("add returns same " + (r === c) + " size " + c.size());
out("add proxy " + c.add($(".Order").first()) + " size " + c.size());
out("first empty " + $("").first());
out("attr " + $(po).attr("name") + " " + $(".performs").attr("source"));
out("toString " + po + " | " + $(po).objectRefs().first());
out("doc " + JSON.stringify($(".Customer").first().documentation));
out("unnamed junction name " + JSON.stringify($("junction").first().name));
out("model " + model.name + " purpose " + model.purpose + " type " + model.type);
```

**`create.ajs`**: generation.
```js
function out(s) { console.log("OUT|" + s); }
var app = model.createElement("application-component", "CRM");
var wrongFolder = $("folder").filter(".Business").first();
var svc = model.createElement("application-service", "CRM API", wrongFolder);   // -> Application folder
out("svc folder " + $(svc).parent().first().name);
var sub = $("folder").filter(".Application").first().createFolder("Sub");
var db = model.createElement("data-object", "CRM DB", sub);
var rel = model.createRelationship("realization-relationship", "", app, svc);
var acc = model.createRelationship("access-relationship", "reads", app, db);
out("access " + acc.accessType);
var v = model.createArchimateView("Generated");
var a = v.add(app, 20, 20, -1, -1);
var s = v.add(svc, 300, 20, 140, 60);
out("bounds " + JSON.stringify(a.bounds));
var g = v.createObject("group", 10, 200, 400, 200);
var inner = g.add(db, 20, 40, -1, -1);
var conn = v.add(rel, a, s);
var n = v.createObject("note", 500, 200, 185, 80); n.text = "Generated by script";
var ref = v.createViewReference($(".Main View").first(), 500, 320, -1, -1);
var nested = v.add(model.createElement("node", "Auto"), 30, 260, 60, 40, true);   // autoNest into group
out("autoNest parent " + $(nested).parent().first().type);
out("new elements " + $("element").size());
model.save(__DIR__ + "../models/jarchi-create.archimate");
```

**`props.ajs`**: properties, name, documentation, purpose.
```js
function out(s) { console.log("OUT|" + s); }
var c = $(".Customer").first();
c.prop("Owner", "Sales"); c.prop("Owner", "Marketing", true); c.prop("Owner", "Ops");  // updates both
out("keys " + c.prop() + " first " + c.prop("Owner") + " all " + c.prop("Owner", true));
out("missing " + c.prop("Nope"));
c.prop("", "empty key"); c.prop("NullVal", null); c.prop(null, "x");
var sa = $(".Shop App").first(); sa.removeProp("owner"); sa.prop("cost", "2000");
$("business-role").prop("Layer", "Business");                                   // collection setter
$(".Place Order").objectRefs().first().prop("ViaDmo", "yes");                    // lands on the concept
$(".Order").first().documentation = "Doc";
$(".Main View").first().prop("Audience", "All");
model.purpose = "Changed purpose"; model.prop("Version", "2");
$(".Buyer").first().name = "Purchaser";
$(".Grow Revenue").objectRefs().first().name = "Grow Profit";                    // renames the concept
out("renamed " + $(".Grow Profit").size());
model.save(__DIR__ + "../models/jarchi-props.archimate");
```

**`delete.ajs`**: cascades.
```js
function out(s) { console.log("OUT|" + s); }
$(".Place Order").first().delete();               // dmo + 4 rels (+ their connections) + concept
out("rels left " + $("relationship").size());
$(".Shop App").objectRefs().first().delete();     // diagram object only (+ its connection)
out("shop app still " + $(".Shop App").size());
$(".App Server").objectRefs().first().delete(false);  // children reparented to the view
$("#id-bb705a89836645518c98485daf2e57bf").delete();   // group by id
$(".Second View").first().delete();
$("folder").filter(".Relations").first().delete();    // system folder: no-op
out("folders " + $("folder").size());
model.save(__DIR__ + "../models/jarchi-delete.archimate");
```

**`errors.ajs`**: error texts, error object shape, no partial command.
```js
function out(s) { console.log("OUT|" + s); }
function attempt(label, f) {
  try { f(); out(label + " OK"); }
  catch (e) { out(label + " ERR typeof=" + typeof e + " str=" + String(e) + " msg=" + e.message); }
}
var cu = $(".Customer").first(), go = $(".Grow Revenue").first();
attempt("bad element type", function () { model.createElement("no-such", "x"); });
attempt("bad rel type", function () { model.createRelationship("no-such", "", cu, go); });
attempt("invalid rel", function () { model.createRelationship("composition-relationship", "", cu, go); });
attempt("zero width", function () { $(".Main View").first().add(go, 0, 0, 0, 10); });
attempt("ends mismatch", function () {
  var v = $(".Main View").first(), r = $(".performs").first();
  v.add(r, $(".Place Order").objectRefs().first(), $(".Buyer").objectRefs().first());
});
attempt("missing specialization", function () { cu.specialization = "Nope"; });
attempt("empty specialization", function () { cu.specialization = ""; });
attempt("prop number", function () { cu.prop("n", 3); });
attempt("name number", function () { cu.name = 3; });
attempt("fontSize fraction", function () { $(".Customer").objectRefs().first().fontSize = 9.5; });
attempt("bad color", function () { $(".Customer").objectRefs().first().fillColor = "red"; });
attempt("filter non-boolean", function () { $("element").filter(function (e) { return e.name; }); });
attempt("bad isAllowed", function () { $.model.isAllowedRelationship("x", "y", "z"); });
attempt("delete model", function () { model.delete(); });
attempt("unknown prop write", function () { var c = $(".Main View").first(); c.foo = 1; out("foo " + c.foo); });
attempt("isAllowed", function () { out("allowed " + $.model.isAllowedRelationship("assignment-relationship", "business-actor", "business-role")); });
out("unchanged " + $("element").size() + " " + $("relationship").size());
try { exit(); } catch (e) { out("exit caught " + e + " " + typeof e); }
console.log(null); console.log("a", 1, true); console.log({k: 1}); console.log([1, 2]); console.log(undefined);
```
(The `console.log` lines at the end check formatting; compare the full stdout of that run.)

**`style.ajs`**: appearance and geometry.
```js
var d = $(".Customer").objectRefs().first();
console.log("OUT|defaults " + d.fillColor + " " + d.fontColor + " " + d.lineColor + " " + d.textAlignment + " " + d.textPosition + " " + d.figureType);
d.fillColor = "#ff0000"; d.lineColor = "#00ff00"; d.fontColor = "#0000ff";
d.fontSize = 12; d.fontStyle = "bold"; d.fontName = "Arial"; d.lineWidth = 2;
d.opacity = 300; d.outlineOpacity = -5;                 // clamped
d.textAlignment = TEXT_ALIGNMENT.LEFT; d.textPosition = TEXT_POSITION.BOTTOM; d.gradient = GRADIENT.TOP;
d.figureType = 1;
var b = d.bounds; b.x += 5; d.bounds = b; $(".Buyer").objectRefs().first().bounds = {y: 100};
$(".Place Order").objectRefs().first().fillColor = null;         // back to default
var c = $(".performs").objectRefs().first();
c.labelVisible = false; c.textPosition = 5; c.lineColor = "#123456";
c.addRelativeBendpoint({startX: 10, startY: 0, endX: -10, endY: 0}, 0);
$(".Shop App").outRels().objectRefs().first().deleteAllBendpoints();
$(".Main View").first().connectionRouter = CONNECTION_ROUTER.MANHATTAN;
model.save(__DIR__ + "../models/jarchi-style.archimate");
```

**`specialization.ajs`**
```js
function out(s) { console.log("OUT|" + s); }
model.createSpecialization("VIP", "business-actor");
try { model.createSpecialization("VIP", "business-actor"); } catch (e) { out("dup " + e.message); }
model.createSpecialization("Owner", "serving-relationship");
var cu = $(".Customer").first(); cu.specialization = "VIP";
$("serving-relationship").first().specialization = "Owner";
out("read " + cu.specialization + " via dmo " + $(cu).objectRefs().first().specialization);
out("find " + model.findSpecialization("VIP", "business-actor").name + " count " + model.specializations.length);
cu.specialization = null;
out("cleared " + cu.specialization);
cu.specialization = "VIP";
model.save(__DIR__ + "../models/jarchi-specialization.archimate");
```

**`reconnect.ajs`**: relationship ends and view updates (single occurrences only).
```js
function out(s) { console.log("OUT|" + s); }
var r = $(".performs").first();                      // Buyer -> Place Order, shown in Main View
r.source = $(".Customer").first();                   // Customer is on Main View: connection moves
out("source " + r.source.name + " conns " + $(r).objectRefs().size());
var t = $("serving-relationship").first();           // Order Service -> Place Order
t.target = $(".Shop Rollout").first();               // not on any view: connection deleted (if valid)
out("serving conns " + $(t).objectRefs().size());
out("outRels order " + $(".Customer").outRels().attr("name"));
model.save(__DIR__ + "../models/jarchi-reconnect.archimate");
```
(If `serving` Application Service → Work Package is invalid, the script records the error text
instead; adjust the target to a valid one after the first oracle run.)

**`new-model.ajs`**: `$.model.create`, current model switch, save of a fresh model.
```js
var m = $.model.create("Scratch").setAsCurrent();
var a = model.createElement("business-actor", "A"), b = model.createElement("business-role", "B");
model.createRelationship("assignment-relationship", "", a, b);
var v = model.createArchimateView("V"); v.add(a, 10, 10, -1, -1); v.add(b, 200, 10, -1, -1);
console.log("OUT|" + $("element").size() + " " + model.name);
m.save(__DIR__ + "../models/jarchi-new-model.archimate");
```

**`load-exit.ajs`** + helper **`lib/helper.js`**
```js
// lib/helper.js
var HELPER_LOADED = true;
function tag(o) { o.prop("Tagged", "yes"); }
```
```js
// load-exit.ajs
load(__DIR__ + "lib/helper.js");
console.log("OUT|helper " + (typeof HELPER_LOADED) + " dir ends with slash " + /[\/\\]$/.test(__DIR__));
$("business-actor").each(tag);
model.save(__DIR__ + "../models/jarchi-load-exit.archimate");   // saved before exit: contains the tag
$(".Customer").first().name = "After save";                     // applied but not saved
exit();
console.log("OUT|not reached");
```

**`jarchi-suite`**: jArchi's own assertion scripts
(`sources/jarchi/com.archimatetool.script.tests/testdata/test-*.ajs` with `testutils.js`) run
in Beam directly (they assert, no oracle needed). Their `testutils.js` uses
`Java.type("java.util.Objects")`; give Beam's harness a local replacement `testutils.js` with
`Objects.equals` written in JS.

### 4.3 What the first oracle run must settle (feed into this file and the error log)

String form and `.message` of host exceptions; `console.log` of JS objects/arrays/`undefined`;
Graal conversion rules for `name = 3`, `fontSize = 9.5`, `"12"`; whether Graal exposes
`Array.prototype` methods (`forEach`, `map`) on collections; `$(array)` and `$(collection)`
behaviour; default appearance values returned by getters on a fresh workspace; whether
`$.fs.deleteFile` and `console.warn` exist (source says no).

#### 4.3.1 Settled by the first run (2026-10-14; Archi 5.10.0, jArchi 1.12.0, GraalJS 24.1.2, Java 21)

Expectations: `tests/fixtures/jarchi/` (README there has the command). The scripts that ran are the
committed `tests/jarchi-oracle/*.ajs`, a reduced version of 4.2 (`errors.ajs` has no specialization /
number-conversion / colour / filter cases, `style.ajs` only fill/font colour, alignment, position,
figure type, bounds). No script aborted. Error-log entry 2026-10-14 "Erster jArchi-Oracle-Lauf".

- **Host exception `.message`** (caught in JS; message only, no class prefix):
  - `createElement("no-such")` → `Could not create element of type: no-such`
  - `createRelationship("no-such", ...)` → `Could not create relationship of type: no-such`
  - invalid ArchiMate relationship → `Invalid relationship of type composition-relationship`
  - `view.add(el, 0, 0, 0, 10)` → `Width or height cannot be zero or less`
  - `view.add(rel, wrongSrc, wrongTgt)` → `Invalid connection, source and target must match relationship source and target`
  - `$.model.isAllowedRelationship("x","y","z")` → `Invalid type name.`
  - `model.delete()` → `delete() is not implemented for archimate-model: Fixture Basic`
  - None of these changes the model (`unchanged 13 9`).
- **`exit()`** throws the JS string `"__EXIT__"` (`typeof` `string`); `try/catch` swallows it and the script
  continues. Uncaught, Archi prints `Exited` (no `OUT|`) and the script stops; edits after the last
  `model.save` are not on disk.
- **Console**: `console.log(a, b, c)` joins `toString` of each argument with one space (`OUT|log a 1 true`);
  each call ends in LF, while Archi's own lines (`[Core] Loaded model: '...'`, `Exited`, stderr) end in CRLF.
  `null` prints `(null)` (source, `Console.toString`; not exercised).
- **Getter defaults on a fresh workspace** (Business actor diagram object without style attributes):
  `fillColor` `#ffffb5` (computed default, never `null`), `fontColor` `#000000`, `textAlignment` 2,
  `textPosition` 0, `figureType` 0. `fillColor = null` removes the attribute and the getter returns the
  default again (`reset #ffffb5`).
- **`bounds`** is a Java `Map`: `b.x` read/write works and `d.bounds = b` / `= {y: 100}` (partial) apply, but
  `JSON.stringify(bounds)` gives `{}` (the `create`/`style` expectations contain `bounds {}`). Beam must print
  `{}` too, or the scripts must stop stringifying bounds.
- **`view.viewpoint`** is also a Java `Map` (`{id, name}`): `JSON.stringify(view.viewpoint)` gives `{}`
  (`viewpoint` expectation, `OUT|json {}`). No viewpoint reads `id ""` / `name "None"`; an unknown id sets
  "None" without an exception; `$(".Main View").attr("viewpoint", id)` works on a collection;
  `isAllowedConceptForViewpoint` returns `false` for an unknown type name and `true` for relationship types
  (viewpoints list no relationships, error-log 2026-10-14 "Viewpoint oracle").
- **Collections**: `coll.add(proxy)` returns `true` (Java `ArrayList.add`) and appends; `coll.add(coll2)` returns
  the same collection (`r === c` true). `prop()` returns a Java list printing as `[Owner]`;
  `prop(k, true)` prints `[Ops, Ops]`; missing key → `null`.
- **Properties**: `prop("", v)` adds a property with an empty key (written without `key` attribute);
  `prop("NullVal", null)` and `prop(null, "x")` are silent no-ops; `prop(k, v)` without duplicate flag updates
  **all** properties with key `k`.
- **Creation**: `createElement(type, name, wrongFolder)` puts the element in its default folder; size `-1`
  gives 120x55; `add(..., autoNest=true)` nests into the diagram object underneath (relative bounds) and adds no
  relationship; new access relationships default to `write` (`accessType` getter `write`, attribute absent);
  setting `read` writes `accessType="1"`.
- **`$(dmo).parent()`** of a nested diagram object is the parent diagram object (`Host`).
- Still open (not exercised): Graal conversions for `name = 3` / `fontSize = 9.5` / `"12"`, `Array.prototype`
  methods on collections, `$(array)`, `console.log` of JS objects/arrays/`undefined`.
