# jArchi bridge: how the JS API maps onto the EMF model

Source: `sources/jarchi` (archi-scripting-plugin v1.12.0) and `sources/archi` (release_5.10.0).
Abbreviations: `JS` = `jarchi/com.archimatetool.script/src/com/archimatetool/script`,
`DOM` = `JS/dom/model`, `CL` = `archi/com.archimatetool.commandline/src/com/archimatetool/commandline`,
`ED` = `archi/com.archimatetool.editor/src/com/archimatetool/editor`.
(Installed runtime here is jArchi 1.11.0 — see `knowledge/headless-cli.md`; differences to 1.12 not checked.)

Related: [commands-and-editing.md](commands-and-editing.md), [relationship-rules.md](relationship-rules.md),
[file-format.md](file-format.md), project KB `knowledge/api-cheatsheet.md`.

## 1. Entry points / globals

Globals are contributed via the `com.archimatetool.script.dom` extension point in
`jarchi/com.archimatetool.script/plugin.xml` (l.226–253) and bound by
`RunArchiScript.defineExtensionGlobalVariables()` (`JS/RunArchiScript.java`). Then the provider
evaluates `jarchi/com.archimatetool.script/js/init.js` before the user script (`JS/JSProvider.java`).

| JS global | Java class / source | Notes |
|---|---|---|
| `model` | `DOM/CurrentModel.java` (extends `ArchimateModelProxy`) | GUI: model of active workbench part. **CLI: `CommandLineState.getModel()`**, i.e. the `--loadModel`/`--createEmptyModel` model. Throws `ArchiScriptException` if unset |
| `selection` | `DOM/Selection.java` (extends `EObjectProxyCollection`) | Filled only if `PlatformUI.isWorkbenchRunning()` → **always empty headless** |
| `$` / `jArchi` | `init.js`: `function jArchi(obj){ return obj == selection ? obj : model.find(obj || ""); }` | so `$("element")` == `model.find("element")` |
| `$.model` (`jArchiModel`) | `DOM/Model.java` | `create(name)`, `load(path)`, `isAllowedRelationship(rel, src, tgt)`, `renderViewAs*` |
| `$.fs` (`jArchiFS`) | `JS/dom/jarchi/FS.java` | file helpers |
| `console` | `JS/dom/ui/Console.java` | headless → `System.out.println` |
| `window.alert/confirm/prompt/promptOpenFile…` | `init.js` → JFace/SWT dialogs on `shell` | `shell` is only defined when the workbench runs (`defineGlobalVariables`) — unusable headless |
| `exit()/quit()` | `init.js` throws `"__EXIT__"`, caught in `RunArchiScript.printException` | |
| `__SCRIPTS_DIR__`, `workbench*`, `shell` | `RunArchiScript.defineGlobalVariables` | last three GUI only |

## 2. The proxy layer (`com.archimatetool.script.dom.model`)

Every JS-visible object is a thin Java wrapper around one `EObject`.
`EObjectProxy.get(EObject)` (`DOM/EObjectProxy.java` l.54) is the factory (Java 21 pattern switch):

| EMF type | Proxy |
|---|---|
| `IArchimateModel` | `ArchimateModelProxy` |
| `IArchimateElement` | `ArchimateElementProxy` (→ `ArchimateConceptProxy`) |
| `IArchimateRelationship` | `ArchimateRelationshipProxy` (→ `ArchimateConceptProxy`) |
| `IArchimateDiagramModel` / `ISketchModel` / `ICanvasModel` | `ArchimateDiagramModelProxy` / `SketchDiagramModelProxy` / `CanvasDiagramModelProxy` (→ `DiagramModelProxy`) |
| `IDiagramModelNote` (legend / plain) | `DiagramModelLegendProxy` / `DiagramModelNoteProxy` |
| `IDiagramModelGroup`, `IDiagramModelReference` | `DiagramModelGroupProxy`, `DiagramModelReferenceProxy` |
| other `IDiagramModelObject` | `DiagramModelObjectProxy` (→ `DiagramModelComponentProxy`) |
| `IDiagramModelConnection` | `DiagramModelConnectionProxy` |
| `IFolder` | `FolderProxy` |
| anything else (e.g. `IProperty`, `IBounds`) | `null` — not reachable as proxy |

- A **new proxy instance per access**; identity is via `equals/hashCode` on the wrapped EObject.
- `getReferencedEObject()`: diagram components override it (`DiagramModelComponentProxy` l.65) to
  return the underlying concept. Hence `.prop()`, `.documentation`, `.type`, `.specialization`
  on a **diagram object read/write the concept**, not the diagram object.
- Collections: `EObjectProxyCollection` implements the jQuery-like API (`find/filter/children/
  parent/each/attr/…`); selectors parsed in `DOM/SelectorFilterFactory.java` (`*`, `#id`,
  `.name`, type names, `concept`, `element`, `relationship`, `view` …).
- Attribute access (`obj.name`, `obj.source = x`) is routed through protected
  `attr(String)` / `attr(String, Object)` overrides per proxy (e.g. `ArchimateRelationshipProxy`
  handles `source`/`target`, `ArchimateModelProxy` handles `purpose`).

## 3. Every write goes through `CommandHandler`

`JS/commands/CommandHandler.java`:

```java
public static void executeCommand(ScriptCommand cmd) {
    if(!cmd.canExecute()) return;
    cmd.perform();                       // mutate the EMF model NOW
    CommandStack stack = (CommandStack)cmd.getModel().getAdapter(CommandStack.class);
    if(stack != null) compoundcommands.computeIfAbsent(stack, s -> new ScriptNonNotifyingCompoundCommand()).add(cmd);
    RefreshUIHandler.refresh();
}
public static void finalise() {          // called in RunArchiScript's finally{}
    for(e : compoundcommands.entrySet()) e.getKey().execute(e.getValue());   // execute() is a no-op
}
```

- `ScriptCommand` (`JS/commands/ScriptCommand.java`) is a GEF `Command` whose `execute()` is
  final and **empty**; work happens in `perform()`; `redo()` = `perform()`. Model is found by
  walking `eContainer()`.
- `ScriptCommandWrapper` adapts any Archi editor command (`cmd.execute()` inside `perform()`).
  `SetCommand` = `ScriptCommandWrapper(new EObjectFeatureCommand("Script", eObject, feature, value))`
  — so a set to the current value is silently skipped (`EObjectFeatureCommand.canExecute`).
- Result: a whole script run becomes **one undoable `NonNotifyingCompoundCommand` per model**
  ("Script" label), pushed at the end.
- **No rollback on error:** `RunArchiScript.run()` catches the exception, prints 5 stack lines
  to stderr, and still calls `CommandHandler.finalise()` — partial edits remain in memory (and
  are one undo step in the GUI).
- Models created with `$.model.create()` have **no CommandStack** (`Model.create`, comment "Don't
  add a CommandStack") → commands are performed but not recorded.
- Headless: the stack exists (set by `EditorModelManager.load` / `CommandLineState.setModel`) but
  nothing ever undoes it; GUI refresh (`RefreshUIHandler`) and editor closing
  (`EditorManager.closeDiagramEditor`) are guarded by `PlatformUI.isWorkbenchRunning()`.

## 4. Key operations

### 4.1 Properties — `EObjectProxy.prop(...)` (`DOM/EObjectProxy.java` l.256–420)

| Call | Implementation |
|---|---|
| `prop()` | distinct keys in order (`getPropertyKey`) |
| `prop(k)` | first value or `null`; `prop(k, true)` → list of all values |
| `prop(k, v)` | `addOrUpdateProperty`: **every** existing `IProperty` with key `k` gets `SetCommand(PROPERTY__VALUE, v)`; if none, `AddPropertyCommand` appends a new `IProperty(k, v)` |
| `prop(k, v, true)` | always append (duplicates allowed) |
| `removeProp(k[, v])` | `RemovePropertiesCommand` on all matches |
| null key/value | ignored (no-op) |

Works on `getReferencedEObject() instanceof IProperties` (concepts, views, model, folders…).

### 4.2 Creation — `ArchimateModelProxy` → package-private `DOM/ModelFactory.java`

| JS | Java path | Checks / behaviour |
|---|---|---|
| `model.createElement(type, name[, folder])` | `ModelFactory.createElement` → `AddElementCommand(folder, el)` | `type` kebab→Camel (`ModelUtil.getCamelCase`) must be an `ArchimateElement` subclass; wrong/missing folder → `model.getDefaultFolderForObject(el)`; all args same model (`ModelUtil.checkComponentsInSameModel`) |
| `model.createRelationship(type, name, src, tgt[, folder])` | `ModelFactory.createRelationship` → `AddRelationshipCommand` | **`ArchimateModelUtils.isValidRelationship(source, target, eClass)`** (concept-level: matrix + junction rules) else `ArchiScriptException`; `perform` = `relationship.connect(src,tgt)` + add to folder |
| `$.model.isAllowedRelationship(rel, srcType, tgtType)` | `Model.isAllowedRelationship` → `ArchimateModelUtils.isValidRelationship(EClass, EClass, EClass)` | type-level only |
| `rel.source = x` / `setSource` | `ArchimateRelationshipProxy.setSource(src, true)` | validity check again; then for every view: reconnect each connection to the **first** diagram instance of the new source, or **delete** the connection if none (mirrors GUI reconnect, see commands-and-editing §4.3). `connect()` removes the connection at both ends and appends it at both, so the unchanged end's list is reordered too; "first" is HashSet order (oracle: `tests/build-fixture-reconnect.ajs`) |
| `model.createArchimateView(name[, folder])` | `ModelFactory.createView(VIEW_ARCHIMATE)` | anonymous `ScriptCommand` adding to Views folder; also `createSketchView`, `createCanvasView` |
| `folder.createFolder(name)` / `folder.add(x)` | `ModelFactory.createFolder` / `addObject` / `addFolder` | `ModelUtil.isCorrectFolderForObject` / `canAddFolder` enforced |
| `model.createSpecialization(name, type[, image])` | `ModelFactory.createProfile` → `AddListMemberCommand` on `model.getProfiles()` | duplicate name+type rejected |
| `view.add(element, x, y, w, h[, autoNest])` | `ArchimateDiagramModelProxy.add` → `ModelFactory.addArchimateDiagramObject` → `ArchimateDiagramModelFactory.createDiagramModelArchimateObject(el)` (editor factory: figure type, text pos/alignment, default colours, gradient from **preferences**) → `createDiagramObject` | `w/h == -1` → provider default size (`createBounds`); `<= 0` rejected; `autoNest=true` picks the topmost object under (x,y) via `ModelUtil.getNestedParentAndBounds`. **No ARM** — nested relationships are *not* created |
| `view.add(relationship, srcDmo, tgtDmo)` | `ModelFactory.addArchimateDiagramConnection` | both ends ArchiMate, same view, and `src.concept == rel.source && tgt.concept == rel.target`; `perform` = `dmc.connect(src,tgt)`. No circular-bendpoint insertion |
| `view.createObject("note"/"group"/"diagram-model-legend", …)` | `ModelFactory.createDiagramObject(type)` | Archimate-view-only for note/legend |
| `view.createViewReference(otherView, x, y, w, h)` | `ModelFactory.createViewReference` → `IDiagramModelReference.setReferencedModel(dm)` | not to itself |
| `view.createConnection(a, b)` | `ModelFactory.createDiagramConnection` | plain (non-ArchiMate) connection; rejected between two ArchiMate components |
| `dmo.bounds = {...}` | `SetCommand(DIAGRAM_MODEL_OBJECT__BOUNDS, newBounds)` | plain set, **not** `SetConstraintObjectCommand` (no child shifting) |
| `parent.add(dmo, x, y)` | `MoveDiagramObjectCommand` (reparent within same view) | |
| `model.merge(file…)` | `ScriptCommandWrapper(ModelImporter.getCommand(...))` | uses `com.archimatetool.modelimporter` |

### 4.3 Deletion (`delete()` per proxy) — cleanup is implemented in the proxies

| Proxy | Order of operations |
|---|---|
| `ArchimateConceptProxy.delete()` (`DOM/ArchimateConceptProxy.java` l.109) | 1. every diagram instance (`objectRefs()`) `.delete()`; 2. every `inRels()`/`outRels()` `.delete()` (recursive → rel-on-rel); 3. `DeleteFolderObjectCommand` |
| `ArchimateRelationshipProxy.delete()` | `DisconnectRelationshipCommand` (`relationship.disconnect()`) then `super.delete()` |
| `DiagramModelObjectProxy.delete([deleteChildren])` | attached connections `.delete()`, children `.delete()` (or reparent with `false`), then `DeleteDiagramModelObjectCommand` — **concept is kept** |
| `DiagramModelConnectionProxy.delete()` | connections on this connection first, then `DisconnectConnectionCommand` — relationship kept |
| `DiagramModelProxy.delete()` | view references (`objectRefs()`) first, child objects, close editor (GUI), `DeleteFolderObjectCommand` |
| `FolderProxy.delete()` | only USER folders; deletes children recursively, then the folder |

Same semantics as the GUI (`DeleteCommandHandler`), but a different code path (jArchi's own
`JS/commands/*` commands, not `DeleteArchimateElementCommand` etc.).

## 5. CLI: loading, running, saving

The CLI app is `com.archimatetool.commandline.app`; `CL/CentralScrutinizer.java` collects all
`ICommandLineProvider`s, sorts them by `getPriority()` (l.156) and calls `run()` in order
(`--abortOnException` / `-a` stops on the first failure):

| Priority (`CL/ICommandLineProvider.java`) | Provider | Option |
|---|---|---|
| 10 `PRIORITY_LOAD_OR_CREATE_MODEL` | `CL/providers/LoadModelFromFileProvider` | `--loadModel <file>` → `IEditorModelManager.INSTANCE.load(file)` (resource load + `ModelCompatibility` fixes + CommandStack + `IArchiveManager` + `loadImages`), then `CommandLineState.setModel` |
| 10 | `CL/providers/CreateEmptyModelProvider` | `--createEmptyModel [template]` (**not** `--createModel`) |
| 20 `PRIORITY_IMPORT` | csv / xmlexchange / modelimporter providers | |
| 30 `PRIORITY_RUN_SCRIPT` | `jarchi/com.archimatetool.script.commandline/.../RunScriptProvider` | `--script.runScript <file>` → `new RunArchiScript(file).run()` |
| 40 | report / export providers | |
| 50 `PRIORITY_SAVE_MODEL` | `CL/providers/SaveModelProvider` | `--saveModel <file>`: `setVersion`, `setFile`, `IArchiveManager.saveModel()`, `markSaveLocation` |

Saving from a script: `ArchimateModelProxy.save([path])` (`DOM/ArchimateModelProxy.java` l.85–111):
sets file (refuses if same file open in GUI), `setVersion(ModelVersion.VERSION)`,
**runs `ModelChecker.checkAll()`** (throws `IOException "Model has lost integrity"` and prints each
error) and then `IArchiveManager.saveModel()` (archive `.archimate` zip only if the model has
images, else plain XML — `ED/model/impl/ArchiveManager.saveModel`). `--saveModel` does **not**
run `ModelChecker`; the GUI `EditorModelManager.saveModel` does (l.488). `save()` does **not**
mark the CommandStack save point. `save()` with no file set is a silent no-op.

`RunArchiScript.run()` swallows script exceptions (unless test flag `throwExceptions`), so the
CLI's exit status does not necessarily reflect a script failure — check stderr (the project runner
`tools/run-jarchi.ps1` prints both streams).

## 6. Other headless differences

- `selection` empty; `window.*` dialogs need `shell` → hang/fail (see CLAUDE.md golden rules).
- `$.model.load(path)`: GUI → `openModel` (registered, visible in tree); CLI → `load` only.
- `isModelLoaded`/`getLoadedModels` return false/empty headless.
- Editor-side defaults still apply headless: `createDiagramModelArchimateObject` reads
  `ArchiPlugin` preferences, `createBounds` uses `ObjectUIFactory` providers' default sizes —
  results depend on the workspace's preference store.
- `renderViewAs*` / `renderViewToSVG` do render via GEF/Draw2D figures offscreen
  (`Model.getImageLoader`, `SVGExportProvider`) — the only rendering path jArchi touches.

---

## 7. What jArchi oracle scripts actually exercise

When beam uses Archi+jArchi headless as a test oracle, these Archi code paths are hit:

| Exercised (oracle-worthy) | Code |
|---|---|
| File load incl. compatibility upgrades, ID handling, archive/images | `EditorModelManager.load`, `ModelCompatibility`, `ArchiveManager` ([file-format.md](file-format.md)) |
| File save / serialization | `IArchiveManager.saveModel`, `ModelVersion` |
| Integrity checker | `ED/model/ModelChecker.checkAll` (only via `model.save()`) |
| Relationship validity (concept + type level, junctions) | `ArchimateModelUtils.isValidRelationship`, `RelationshipsMatrix` ([relationship-rules.md](relationship-rules.md)) |
| Default folder placement / folder rules | `IArchimateModel.getDefaultFolderForObject`, `ModelUtil.isCorrectFolderForObject` |
| EMF back-reference bookkeeping | `ArchimateRelationship.connect/disconnect/setSource`, `DiagramModelConnection.connect`, `DiagramModelArchimateObject.eInverseAdd/Remove` |
| Diagram object defaults (size, figure type, colours, text pos) | `ArchimateDiagramModelFactory`, `ObjectUIFactory` providers |
| Specializations/profiles, properties, features | `IProfile`, `IProperty`, `FeatureCommand`, `EObjectFeatureCommand` |
| Image/SVG export (if called) | `SVGExportProvider`, GEF figures |

**Not** exercised — must be tested another way (unit tests, manual GUI comparison):

| Not hit by jArchi | Why |
|---|---|
| GEF edit policies & GUI commands: `CreateDiagramArchimateObjectCommand`, `CreateDiagramArchimateConnectionWithDialogCommand`, `ArchimateDiagramConnectionPolicy`, `SetConstraintObjectCommand`, `ReconnectDiagramConnectionCommand`, `DeleteCommandHandler`, `DeleteFromModelAction` | jArchi has parallel commands in `JS/commands` and `ModelFactory` |
| Nested-element ARM (`CreateNestedArchimateConnectionsWithDialogCommand`), relationship-reuse dialog | GUI/dialog only; `view.add` never creates relationships |
| Container resize child-shifting, circular-connection bendpoints | only in `SetConstraintObjectCommand` / `CreateDiagramConnectionCommand` |
| Locking (`ILockable`) | ignored by jArchi |
| Undo/redo behaviour | stack filled but never undone headless; GUI undo is one compound per script |
| Viewpoint-based palette/ghosting, live figure rendering, nested-connection hiding (`NestedConnectionEditPartFilter`), editparts, animation | rendering/UI; only offscreen `renderViewTo*` touches figures ([rendering.md](rendering.md)) |
| EMF notification fan-out to UI (`PROPERTY_ECORE_EVENT`, `EVENTS_START/END`) | no listeners registered headless (`load` ≠ `registerModel`) |

Practical consequence: the oracle validates **data semantics** (what ends up in the saved file,
which relationships are legal, what delete removes), not interaction semantics. For beam, compare
the *saved XML* (normalized) and script-printed queries, not intermediate events.
