# Archi internals: commands, editing, undo/redo

How Archi 5.10 (`sources/archi`, tag `release_5.10.0`) mutates a model. All paths are relative
to `sources/`. Abbreviations: `ED` = `archi/com.archimatetool.editor/src/com/archimatetool/editor`,
`MD` = `archi/com.archimatetool.model/src/com/archimatetool/model`.

Related: [metamodel.md](metamodel.md), [diagram-model.md](diagram-model.md),
[relationship-rules.md](relationship-rules.md), [jarchi-bridge.md](jarchi-bridge.md).

## 1. Big picture

| Layer | Mechanism | Where |
|---|---|---|
| Undo unit | GEF `org.eclipse.gef.commands.Command` (`execute/undo/redo/canExecute/dispose`) | all `*Command.java` |
| History | One GEF `CommandStack` **per model**, stored as an adapter on the `IArchimateModel` | `ED/model/impl/EditorModelManager.java` |
| Grouping | GEF `CompoundCommand`, plus Archi's `NonNotifyingCompoundCommand`, `EObjectNonNotifyingCompoundCommand`, `AlwaysExecutingCompoundCommand` | `ED/model/commands/` |
| Change propagation | EMF `Notification`s via `eAdapters()`; editparts/property sections listen with `LightweightEContentAdapter`; model manager re-broadcasts as `PropertyChangeEvent` | `ED/model/impl/EditorModelManager.java`, `ED/diagram/editparts/*` |
| Integrity | **Not** enforced by the model; each delete/create *command builder* gathers the dependent objects | `ED/views/tree/commands/DeleteCommandHandler.java`, `ED/diagram/commands/DiagramCommandFactory.java` |

Commands mutate the EMF objects directly (`eSet`, `getElements().add/remove`, `connect/disconnect`).
There is no transaction layer (no EMF Transaction / `ChangeRecorder`): undo correctness depends
entirely on each command remembering its old state (old value, list index, old source/target).

## 2. CommandStack attachment (adapter pattern)

`IAdapter` (`MD/IAdapter.java`) is Archi's key/value side-store on model objects:
`getAdapter(key)` walks **up the `eContainer()` chain** until a value is found
(`MD/impl/ArchimateModel.java#getAdapter` → `AdapterHelper.getValue`). So any element, view or
diagram object can find "its" stack via `obj.getAdapter(CommandStack.class)`.

| Who creates the stack | Code |
|---|---|
| GUI new/open model | `EditorModelManager.registerModel()` / `openModel(IArchimateModel)` → private `createNewCommandStack(model)` → `model.setAdapter(CommandStack.class, cmdStack)`; if workbench runs, adds a listener that fires `COMMAND_STACK_CHANGED` on post-change events and registers animation (`AnimationUtil.registerCommandStack`) |
| Plain load (also used headless) | `EditorModelManager.load(File)` sets `new CommandStack()` and an `IArchiveManager` adapter |
| CLI | `CommandLineState.setModel()` (`archi/com.archimatetool.commandline/.../CommandLineState.java`) adds a stack if missing; `CreateEmptyModelProvider` adds one too |
| Diagram editor | `ED/diagram/AbstractDiagramEditor.java` (~l.253) overrides the edit domain's `getCommandStack()` to return `fDiagramModel.getAdapter(CommandStack.class)` — i.e. **tree and all open diagrams of one model share one undo history** |

Dirty state = `CommandStack.isDirty()`; `EditorModelManager.saveModel()` calls
`stack.markSaveLocation()` after `IArchiveManager.saveModel()`. Closing a model disposes the
stack *last* (`closeModel`, comment "GEF Editor(s) will still reference it").

## 3. Change propagation (EMF notifications)

- Every `eSet`/list mutation on an EMF object emits a `Notification` to its `eAdapters()`.
- `ArchimateModel.addModelContentListener()` installs a content adapter on the model root and
  forwards to `IModelContentListener`s (`MD/impl/ArchimateModel.java` ~l.265).
- `EditorModelManager.registerModel()` registers `fEContentListener = this::notifyChanged`,
  which re-fires every notification as `PROPERTY_ECORE_EVENT` (`IEditorModelManager.java` l.36).
  The model tree (`ED/views/tree/TreeModelView.java`) and `AbstractModelView` consume these.
- Diagram editparts attach `LightweightEContentAdapter`s to their own model object and to the
  referenced concept (`AbstractArchimateElementEditPart` l.44–73, `DiagramConnectionEditPart`)
  and refresh figures on change. Property sections do the same (`AbstractECorePropertySection`).
- **Batching:** `NonNotifyingCompoundCommand` fires `PROPERTY_ECORE_EVENTS_START` / `_END`
  around `execute/undo/redo`; listeners (TreeModelView l.836–843, AbstractModelView l.254–267)
  suspend refresh in between. `EObjectNonNotifyingCompoundCommand` does the same by sending
  synthetic `Notification`s with event type `START=999`/`END=1000` to one `EObject`.
- Note `DiagramModelConnection.connect()` assigns `source/target` fields directly (comment
  "TODO: Why isn't this setSource()…") — UI learns about it via the `sourceConnections`/
  `targetConnections` list notifications, not a SET on `source`.

## 4. Command catalogue

### 4.1 Generic

| Command | Behaviour | File |
|---|---|---|
| `EObjectFeatureCommand(label, eObject, feature, newValue)` | captures `eGet(feature)` at **construction**; `execute`=`eSet(new)`, `undo`=`eSet(old)`; `canExecute` false if equal | `ED/model/commands/EObjectFeatureCommand.java` |
| `FeatureCommand` | same for Archi "features" (key/value string bag `IFeatures`) with default-value semantics | `ED/model/commands/FeatureCommand.java` |
| `AddListMemberCommand` / `RemoveListMemberCommand` | generic EList add/remove | `ED/model/commands/` |
| `LockObjectCommand` | `EObjectFeatureCommand` on `LOCKABLE__LOCKED` | `ED/diagram/commands/LockObjectCommand.java` |
| `SetProfileCommand` | set specialization | `ED/model/commands/SetProfileCommand.java` |
| User properties | private `NewPropertyCommand`, `RemovePropertyCommand`, `MovePropertyCommand`, `SortPropertiesCommand` | `ED/propertysections/UserPropertiesSection.java` l.1201+ |

### 4.2 Create

| Action | Command(s) | Notes |
|---|---|---|
| New element in tree | `NewElementCommand(folder, element)` | `ED/views/tree/commands/NewElementCommand.java`; `redo` = `folder.getElements().add`, plus UI requests (select / in-place rename) |
| New view in tree | `NewDiagramCommand` | `ED/views/tree/commands/` |
| New element from palette | `CreateDiagramArchimateObjectCommand` (extends `CreateDiagramObjectCommand`) | `addChild()` sets bounds from request (Junction gets provider default size), `redo()` = `parent.getChildren().add(child)` **then** `dmo.addArchimateConceptToModel(null)` (concept goes into default folder). `undo` reverses incl. `removeArchimateConceptFromModel()` |
| Nested-element ARM on create | inside `CreateDiagramArchimateObjectCommand.execute()` if `ConnectionPreferences.createRelationWhenAddingNewElement()` and parent is an ArchiMate object → `CreateNestedArchimateConnectionsWithDialogCommand` | see 4.5 |
| Note/group/etc. | `CreateDiagramObjectCommand` | |
| New connection | `CreateDiagramArchimateConnectionWithDialogCommand` (ArchiMate) / `CreateDiagramConnectionCommand` (plain) | chosen in `ED/diagram/policies/ArchimateDiagramConnectionPolicy.getConnectionCreateCommand` |

`CreateDiagramArchimateConnectionWithDialogCommand.execute()`:
1. `checkToReuseExistingRelationship()` — if a relationship of the same EClass already links the
   two concepts, a `ChooseRelationDialog` offers to reuse it (sets `fUseExistingRelation`).
2. `super.execute()` → `fConnection.connect(source, target)`; self-loop gets 3 bendpoints
   (`createBendPointsForCircularConnectionCommand`).
3. if not reused → `IDiagramModelArchimateConnection.addArchimateConceptToModel(null)`: adds the
   relationship to its default folder and `relationship.reconnect()`
   (`MD/impl/DiagramModelArchimateConnection.java` l.161).

Validity is checked **before** the command exists, in the edit policy:
`isValidConnectionSource` → `ArchimateModelUtils.isValidRelationshipStart`;
`isValidConnection` → `ArchimateModelUtils.isValidRelationship(srcConcept, tgtConcept, relType)`
(`ArchimateDiagramConnectionPolicy` l.298–363). See [relationship-rules.md](relationship-rules.md).

### 4.3 Move / resize / reconnect

| Command | Behaviour |
|---|---|
| `SetConstraintObjectCommand` (`ED/diagram/commands/`) | a `CompoundCommand`; `execute` = `setBounds(new)` + optional child commands; `undo` restores `fOldPos` (the **`IBounds` object** captured at construction). `canExecute` forbids negative x/y inside a non-diagram container. When resizing a container from N/W and pref `DIAGRAM_OBJECT_RESIZE_BEHAVIOUR == 0`, children are shifted by nested `SetConstraintObjectCommand`s so they stay put on screen |
| `ReconnectDiagramConnectionCommand` | `connect(newSrc, oldTgt)` or `connect(oldSrc, newTgt)`; stores old indexes in source/target connection lists and restores them with `EList.move` on undo; may add circular bendpoints |
| ArchiMate reconnect | `ArchimateDiagramConnectionPolicy.createArchimateReconnectCommand` builds a lazy `CompoundCommand` over **all** diagram instances of the relationship: same view → reconnect; other views → reconnect to first instance of the new concept, or **delete** that connection if absent; optional warning dialog with async undo |
| Model side effect | `DiagramModelArchimateConnection.reconnect()` sets `relationship.setSource/Target` from the diagram ends — i.e. reconnecting on a diagram **rewrites the model relationship** |
| Reparent (drag into container) | `ArchimateContainerLayoutPolicy.getAddCommand` → add commands + optional `CreateNestedArchimateConnectionsWithDialogCommand` when `createRelationWhenMovingElement()` |

Reparent details (`DiagramLayoutPolicy.createAddCommand` / `AddObjectCommand`, remove side
`BasicContainerEditPolicy.RemoveObjectCommand`, GEF runs orphan then add):
- The object is **appended** to the new parent's `children` and gets the dropped rectangle
  (same width/height); its subtree and its `sourceConnections` travel with it, nothing else changes.
- Inside a non-diagram container, negative x/y are clamped to 0 (fix of 2019-06-11); on the
  diagram they stay negative.
- The drop target is the container under the **mouse pointer**; a part never targets itself or
  its descendants. Containers with a layout policy: the diagram, Groups, ArchiMate element figures
  (not Junctions). Notes, references and junctions take no children.
- ARM runs only when the new parent is an ArchiMate element figure (not for the diagram or a Group).
- jArchi's `container.add(diagramObject, x, y)` (`ModelFactory.moveDiagramModelObject`) does the
  same move headless, so it serves as the oracle; it rejects "already a child", "self", other views.

#### A connection that ends at itself: probe (2026-12-25)
`tests/probe-connection-circles.ajs` (Archi 5.10.0, jArchi 1.12.0). Connections that start at a connection are nested in it in the
file, so one that starts at itself has no place there. `ArchimateModelUtils.isValidRelationship` begins with `hasDirectRelationship`:

| Case | Archi |
|---|---|
| R starts or ends at R: `rel.source = rel`, or on the canvas an end of R dropped on another connection of R | refused (jArchi: `ArchiScriptException`; `isValidConnection` is false) |
| R1's source set to R2, which starts at R1: `isValidConnection` | **true**, `ReconnectDiagramConnectionCommand.canExecute` too |
| … the command runs, then `model.save` | `StackOverflowError`, nothing is saved |
| … jArchi `r1.source = r2` | accepted. The view has **no connection left**, `eAllContents` does not find them; the file has the two relationships and `targetConnections` with ids that are gone, and **cannot be opened again** ("This model is incompatible") |
| A file with such a circle as Beam writes it (one connection directly in the figure, the others nested, each with its `source`) | opens with every connection and can be saved; drawing the view ends in a `StackOverflowError` |
| Such relationships that no view shows | open |

So the containment tree has to be whole in the file, while `source` may say anything. Beam refuses every circle
(`crates/archimate-core/src/edit/circles.rs`) and writes one that is there as in the last but one row.

#### Reconnecting a relationship end: oracle (2026-10-14)
`tests/build-fixture-reconnect.ajs` → `tests/fixtures/expected/reconnect-before.archimate` (start
state) and `reconnect.archimate` (after scenarios A–D). jArchi `rel.source = x` / `rel.target = x`
(`jarchi .../dom/model/ArchimateRelationshipProxy.java` l.64–194):
1. `ArchimateModelUtils.isValidRelationship(newSrc, oldTgt, eClass)` (resp. `oldSrc, newTgt`); invalid →
   `ArchiScriptException`, nothing changed. Message (`messages.properties` `ArchimateRelationshipProxy_0/1`,
   `{1}`/`{2}` are proxies, printed as `type: name`), verbatim:
   `Attempt to set target of CompositionRelationship to business-actor: Customer will create invalid relationship between node: App Server and business-actor: Customer`
   `Attempt to set source of CompositionRelationship to goal: Grow Revenue will create invalid relationship between goal: Grow Revenue and system-software: Runtime`
2. `relationship.setSource/Target(new)`. The relationship keeps its place in its folder.
3. For every view (model order), for every connection of the relationship in it: first diagram
   object of the new end in that view (`DiagramModelUtils.findDiagramModelComponentsForArchimateConcept`,
   HashSet order, see below) → `connection.connect(...)`; none → the connection is deleted
   (`DiagramModelConnectionProxy.delete()`: first connections attached *to* the connection, then the
   connection). The other end's object is not checked again.

What the files show:
- **`connect()` re-appends at BOTH ends**, also the end that did not change: `DiagramModelConnection.connect`
  = `disconnect()` (remove from source's `sourceConnections` and target's `targetConnections`) +
  `reconnect()` (append to both). Scenario A (source Buyer→Customer of `df6b…`): Place Order's
  `targetConnections` went from `[df6b 7a26]` to `[7a26 df6b]` although the target stayed. Scenario B
  (target of `0c68…` Buyer→Place Order): Customer's `sourceConnections` `[0c68 df6b]` → `[df6b 0c68]`, i.e.
  the XML `<sourceConnection>` children of the unchanged source object are reordered too. The GUI's
  `ReconnectDiagramConnectionCommand` uses the same `connect()`, so the same holds there (its undo
  restores the old indexes with `EList.move`).
- A moved connection keeps its id, bendpoints and `archimateRelationship`; it becomes a child of the new
  source object's `sourceConnections` (nested sources included).
- Deleting in another view removes the connection, any connection that ends on it (B: the
  association connection Sales → assignment connection), and the ids in the `targetConnections` lists;
  an emptied list drops the attribute. The **model** relationships stay: the association
  Sales → assignment-relationship is still in the model after B, still targeting the (still valid)
  assignment. Diagram objects stay.
- C (new target on no view): connections deleted on both views, model relationship changed; nothing else.

jArchi vs GUI: the GUI (`ArchimateDiagramConnectionPolicy.createArchimateReconnectCommand`, l.142–222)
reconnects, in the edited view, every instance of the connection to the **dropped** object (if the concept
changed; else only the dragged one); in other views it does what jArchi does (first instance or delete,
`createDeleteDiagramConnectionCommand` cascades to attached connections the same way), and skips
reconnects whose `canExecute()` fails. The model change comes from `DiagramModelArchimateConnection.reconnect()`.
"First instance" is **not** deterministic: `findDiagramModelObjectsForElementByIterator` /
`...ConnectionsForRelationByIterator` (`ED/model/DiagramModelUtils.java` l.128–160) walk `eAllContents()` but
collect into a `HashSet` and return `new ArrayList<>(set)`, so both the chosen object and the order in which
several connections of one view are processed (and thus appended) follow identity hash codes. The fixture
keeps each concept at most once per view and each relationship at most once per view. Beam may pick
document order; there is no Archi order to match.

### 4.4 Delete (referential cleanup)

Model objects hold back-references that must stay consistent:
`concept.getSourceRelationships()/getTargetRelationships()` (maintained by
`ArchimateRelationship.setSource/connect/reconnect/disconnect`, `MD/impl/ArchimateRelationship.java`
l.99–184) and a transient `ArchimateElement.diagramObjects` list maintained in
`DiagramModelArchimateObject.eInverseAdd/eInverseRemove` (l.303–318).
`getReferencingDiagramObjects()` filters out dmos whose ancestor chain no longer reaches a model
(`MD/impl/ArchimateElement.java` l.55–77) because removing an *ancestor* does not fire
`eInverseRemove` on descendants.

**Model tree delete — `DeleteCommandHandler.delete()`** (`ED/views/tree/commands/DeleteCommandHandler.java`):

1. `getObjectsToDelete()`: for each selected deletable (`IArchimateConcept`, `IDiagramModel`,
   USER `IFolder`): add it, all folder descendants (`addFolderChildElements`), and **all
   relationships of each concept, recursively** — relationships on relationships
   (`addElementRelationships` → `ArchimateModelUtils.getAllRelationshipsForConcept`).
2. Second pass: for each concept add `concept.getReferencingDiagramComponents()` (diagram
   objects + diagram connections in every view); for each diagram add all
   `IDiagramModelReference`s pointing to it (`getDiagramModelReferencesToDelete`, cached scan of
   the Views folder).
3. `createCommands()`: `DeleteDiagramModelCommand`s first (closes editors), then
   `DeleteFolderCommand`, `DeleteArchimateElementCommand`, `DeleteArchimateRelationshipCommand`,
   and `DiagramCommandFactory.createDelete*` for diagram components.
4. One `DeleteElementsCompoundCommand` **per CommandStack** (multi-model selection), executed on
   each stack.

**Diagram delete (Delete key)** — `PartComponentEditPolicy.createDeleteCommand` →
`DiagramCommandFactory.createDeleteDiagramObjectCommand(dmo)` (returns `null` if `ILockable.isLocked()`):
removes the dmo, all its source/target connections (recursively: connections attached to
connections), and all children. **The concept stays in the model.**
`DeleteContainerAction` uses `deleteChildren=false` (children reparented).

**Diagram "Delete from Model"** — `ED/diagram/actions/DeleteFromModelAction.run()`: concept +
recursive relationships, then every referencing diagram component in every view; confirmation
dialog if a concept appears >1 time; one `NonNotifyingCompoundCommand`.

Low-level delete commands:

| Command | execute | undo |
|---|---|---|
| `DeleteArchimateElementCommand` | store `indexOf` **at execute time** (indices shift inside compounds), `folder.getElements().remove` | `add(index, el)` |
| `DeleteArchimateRelationshipCommand` | remove from folder + `relationship.disconnect()` (removes from source/target back-lists, keeps its own `source/target` fields) | re-add + `reconnect()` |
| `DeleteDiagramObjectCommand` | `parent.getChildren().remove` at stored index | re-add at index |
| `DeleteDiagramConnectionCommand` | store list positions, `connection.disconnect()` (connection is *contained* in `source.sourceConnections`, `archimate.ecore` l.303, so disconnect = removal) | `reconnect()` + `EList.move` to old positions |

All are idempotent-ish ("might be already deleted from Command in CompoundCommand" → `index == -1` guard).

### 4.5 Nested-element ARM ("automatic relationship management")

`ED/diagram/commands/CreateNestedArchimateConnectionsWithDialogCommand.java` — a `CompoundCommand`
whose children are created lazily in `execute()`:

- `createConnectionDialogCommands()`: for children (not Junctions) where
  `canAddNewRelationship()` (no existing relationship of a preferred type
  `ConnectionPreferences.getRelationsClassesForNewRelations()` / `…ReverseRelations()`, and at
  least one is valid via `ArchimateModelUtils.isValidRelationship`) → `NewNestedRelationDialog`
  (one child) or `NewNestedRelationsDialog` (many). Selected entries become
  `CreateRelationshipAndDiagramArchimateConnectionCommand` = `AddRelationshipCommand` +
  `CreateDiagramArchimateConnectionCommand`.
- `createNewConnectionCommands()`: for **existing** relationships between parent and child whose
  type `DiagramModelUtils.isNestedConnectionTypeRelationship()` and that have no diagram
  connection yet, add `CreateDiagramArchimateConnectionCommand` (also for relationship-to-
  relationship cases via `findConnection`).
- Whether those nested connections are *drawn* is decided by `NestedConnectionEditPartFilter`
  (rendering concern, see [rendering.md](rendering.md)).

It is GUI-only: the three triggers (palette create `CreateDiagramArchimateObjectCommand`, drag/reparent
`ArchimateContainerLayoutPolicy`, drop from the model tree `ArchimateDNDEditPolicy`) live in GEF edit
policies; dialogs block, so headless it can only be replayed (create relationship + `view.add(rel, src, tgt)`).

Details that matter when porting:
- Everything is computed in `execute()` **before** any sub-command runs, so connections for
  relationships just picked in the dialog are not added twice, and children nested in the same
  drag don't see each other's new connections. Order: dialog picks first, then existing ones.
- Dialog list: `NEW_RELATIONS_TYPES` in `RELATION_KEYMAP` order (composition, aggregation, access,
  assignment, realization, specialization), each kept if `isValidRelationship(parent, child, type)`;
  reverse types come after, flagged "(reverse)" (none by default). Single child: list, first entry
  selected, Cancel button reads "None". Several: one combo per child, `(none)` + types, preselected index 1.
- The viewpoint filter (`isAllowedRelationInViewpoint`) never removes a relationship type:
  `viewpoints.xml` lists no relationships, and an empty list allows all (`Viewpoint.isAllowedConcept`).
- "Missing connection" check is per child and direction: if *no* nested-type relationship
  parent→child already has a connection parent→child, a connection is added for *every* such
  relationship. Junction children get these too (only the dialog skips Junctions).
- Relationship-on-relationship part: for relationships from the parent to a relationship drawn by a
  connection of one of the parent's children (`findConnection`), a connection parent→that connection
  is added. The mirrored case (relationship *from* a relationship *to* the parent) is also connected
  parent→connection, i.e. against the relationship's direction: an Archi bug. Beam leaves it out.

### 4.6 Duplicate and Sort in the model tree (read from the source, 2026-12-22)

`T` = `ED/views/tree`. **Duplicate** (`T/actions/DuplicateAction.java`, `T/commands/DuplicateCommandHandler.java`):
- Only `IArchimateElement` (Junction included) and `IDiagramModel` (ArchiMate, Sketch, Canvas views) can be
  duplicated (`canDuplicate`, `DuplicateCommandHandler.java:72-75`); relationships, folders and the model are
  skipped silently, a mixed selection is fine. Selecting a folder does not duplicate its contents.
- Element: `element.getCopy()` = `EcoreUtil.copy` + a new id; name `name + " (copy)"` (`DuplicateCommandHandler_3`,
  an empty name gives `" (copy)"`, a copy of a copy `"X (copy) (copy)"`). Documentation, properties, features and
  the specialization (`profiles`, the same profile objects) are kept; no relationships, no figures. Appended at the
  **end** of the original's folder.
- View: `EcoreUtil.copy` + `UUIDFactory.generateNewIDs` (every contained object and connection gets a new id), name
  `+ " (copy)"`; everything contained is copied (bounds, bendpoints, appearance, features, documentation,
  properties, viewpoint, `connectionRouterType`, image paths). The copies reference the **same** elements and
  relationships; `source`/`target`/`targetConnections` point to the copied figures (EMF Copier), connections on
  connections too. A `DiagramModelReference` keeps pointing to the original view (to the copy only if the view
  refers to itself). Appended at the end of the original's folder and opened in an editor.
- One `NonNotifyingCompoundCommand` "Duplicate" per model (children "Duplicate Element" / "Duplicate View"); the
  copies are selected afterwards. Order: selection order. Menu text "Dup&licate" (tree context menu, before
  Rename) and Edit > Duplicate, Ctrl+D (`plugin.xml`).

**Sort**: `T/actions/SortFolderAction.java` ("Sort Elements") and `T/commands/SortFolderCommand.java` exist but
**nothing instantiates the action** in Archi 5.10 (not in `TreeModelView.makeActions`, not in a menu, not in
`plugin.xml`), so Archi has no Sort action. The command would sort only `folder.getElements()` (not sub-folders, no
recursion) with `String.compareTo` on the names (case-sensitive) and change the stored order. What users see is the
tree's display sort (`T/TreeModelViewer.java:124-163`): folders first, top-level folders in model order, everything
else by its label with a `Collator` (or the alphanumeric comparator when that preference is on); the model and the
file keep their order. Beam follows Archi: no Sort action (backlog 90d); the display sort is story 103.

### 4.7 Set Concept Type (story 97; oracle 2026-12-22)

`ED/model/commands/SetConceptTypeCommandFactory`, menu `ED/actions/SetConceptTypeExtensionContributionFactory`; oracle
`tests/build-fixture-change-type.ajs` (jArchi `concept.type = …` gives the same model).

- **A new concept with a new id**, appended to its folder. Copied: name, documentation, properties, features. Not copied:
  the specialization and the type's own attributes (access type, strength, …). The folder is kept if it lies in the new
  type's top-level folder, else that folder is used.
- Relationship ends, figures and connections point to the new concept; figures keep their id, place and colours but get
  the default figure type (`type` goes).
- **Elements** (junctions are left out): every type is offered. After all elements are changed, each relationship whose
  type the matrix does not allow (types only, `isValidTypeForElement`) becomes an Association, itself a new
  relationship. The menu asks first, without naming them. `ADD_DOCUMENTATION_NOTE_ON_RELATION_CHANGE` (default off) puts
  "(Changed from Assignment relation)" and an empty line before their documentation.
- **Relationships**: a type is offered when it passes the full rules between the same ends
  (`isValidTypeForRelationship`). The relationship itself counts among those on a junction, so **a relationship on a
  junction can never change its type**, and an invalid one there does not become an Association but stays invalid.
- The order of several converted relationships in their folder is not fixed in Archi (`HashSet`); Beam uses the order
  outgoing, then incoming, per element.
- jArchi's `concept.type` refuses a type that leaves an invalid relationship instead of converting it.
- Undo labels: "Set Element Type", "Set Relation Type".
- **Beam** (`edit/change_type.rs`): the same in one transaction; the question names the relationships, and the command
  carries the ones the user agreed to (`convert`). It checks the rules on the model as it is when it runs and refuses with
  `not-allowed` or `changed`, without a change, if someone else changed a type meanwhile.

### 4.8 Find/Replace in the model tree (read from the source, 2026-12-22)

`ED/ui/findreplace/FindReplaceDialog` (modeless, Ctrl+F) works through `T/TreeModelViewerFindReplaceProvider`:
- Searched: names of the model, elements and views; relationships and **user** folders only with their options.
  Whatever `RenameCommandHandler.canRename` refuses (top-level folders) is never a match.
- The pattern is the quoted text anywhere in the name, case-insensitive unless Case Sensitive; Whole Word adds `\b`.
- Order: the tree as **displayed** (`getSortedChildren`). Find starts at the first selected object, whether it matches
  or not, and does not wrap around ("Not Found").
- Replace renames the first selected object if it matches; otherwise it is a Find. Replace All renames every match in one
  "Rename" compound and selects them.
- **Beam** (`edit/tree.rs` `find`, `Command::Replace`; `web/src/find-replace.ts`): the same, opened with Ctrl+H. The core
  finds, the dialog puts the matches in the order of the tree on screen. Differences: documentation and property values
  on request; the replacement is literal (Archi passes it to `replaceAll`); Whole Word limits the replacement
  too; matches that would not change are skipped (one of them makes Archi's compound not executable).

## 5. Undo/redo semantics worth copying (and not)

- `CommandStack.execute(cmd)` only runs if `canExecute()`; it then pushes and clears redo.
- GEF `CompoundCommand.execute()` calls children's `execute()`, **`redo()` calls children's
  `redo()`** — which is why many commands implement `redo` separately (e.g.
  `CreateDiagramObjectCommand.addChild()` calls `redo()`), and `NonNotifyingCompoundCommand`
  overrides `redo` explicitly ("redo() … is *not* the same as execute()").
- `CompoundCommand.unwrap()` returns the single child if only one (used by `DiagramCommandFactory`).
- `AlwaysExecutingCompoundCommand.canExecute()` is always `true` (children decided lazily).
- `SetConstraintObjectCommand.redo()` deliberately does not call `execute()` "as the user might
  have changed preference in between".
- Weakness: old values captured at construction (`EObjectFeatureCommand`) vs at execute
  (`Delete*Command` indexes) is inconsistent and a source of subtle bugs in compounds.

## 6. Locking

`ILockable` (`MD/ILockable.java`, attribute `locked`) is a **UI guard only**: checked in
`PartComponentEditPolicy`, `DiagramLayoutPolicy.isChildEditPartLocked`, `AbstractBaseEditPart`,
and many actions (`FillColorAction`, `FontAction`, …). Model code and jArchi ignore it.
**Only Canvas-plugin objects implement it** (`com.archimatetool.canvas` `ICanvasModelBlock`, `-Sticky`, `-Image`,
`-Connection`); ArchiMate view figures and connections are never lockable (checked 2026-10-14, see canvas.md §6).

---

## 7. Recommended equivalent design for Rust (beam)

**Recommendation: command pattern over a small set of primitive, invertible ops, recorded into
transactions; delete-cleanup computed inside the command; one batched change event per
transaction to the TS UI.**

| Option | Verdict |
|---|---|
| GEF-style object commands (each with hand-written undo) | Faithful but error-prone (see §5 weakness). Keep only as *high-level intent* layer |
| **Inverse-op undo log** (primitive ops: `Insert{parent, list, index, obj}`, `Remove{…}`, `SetField{id, field, old, new}`, `Connect/Disconnect`) | **Use.** Every high-level command compiles to primitives; the store applies each primitive and *returns its inverse*; undo = apply inverses in reverse. Indices captured at apply time automatically fixes the `indexOf`-at-execute issue |
| Snapshot (clone whole model / persistent data structure like `im`) | Good fallback for bulk ops (import, merge, script runs); memory-heavy for every keystroke. Consider persistent maps so a snapshot is O(1) and use it for "script transaction" undo |

Design points:

1. **Store:** arena/`HashMap<Id, Node>` keyed by Archi string IDs; back-reference indexes
   (`source_rels`, `target_rels`, `diagram_refs_by_concept`, `view_refs_by_view`) maintained
   **only** by the primitive ops — never by callers. Archi needs `getReferencingDiagramObjects`
   filtering because its back-list leaks; an index updated on every subtree insert/remove avoids that.
2. **Transactions = compound commands:** `model.transact(label, |tx| { … })` collects primitives;
   on `Err` roll back applied primitives (Archi has no rollback — a failing command mid-compound
   leaves partial state). One undo-stack entry per transaction; `canExecute` = validation before
   first primitive.
3. **Delete as a closure computation:** `delete(ids)` = compute closure exactly like
   `DeleteCommandHandler.getObjectsToDelete()` (folder descendants → recursive relationships incl.
   rel-on-rel → all referencing diagram objects/connections → connections attached to those,
   recursively → children of deleted diagram objects → `DiagramModelReference`s to deleted views),
   then emit removals in a deterministic order (connections before nodes, children before parents
   is not required but keeps inverse simple). Provide two entry points mirroring Archi:
   `delete_from_model` and `delete_from_view` (only diagram components + attached connections + children).
4. **Connection creation** = one command: validate with the relationship matrix
   ([relationship-rules.md](relationship-rules.md)), insert relationship into default folder (or reuse
   existing one — UI choice, not core), insert diagram connection. **Reconnect** must update the
   model relationship and propagate to other views (reconnect or delete), as Archi does.
5. **ARM** (nested relationships) belongs in the core as a *query* ("suggest relationships for
   parent/child") + a normal create-connection transaction; the dialog is UI.
6. **Change events:** after commit, emit one `ChangeSet { label, ops: [Inserted/Removed/Updated{id, fields}], undo_depth, dirty }`
   over the WASM boundary (serde → JS object). The TS UI updates its SVG incrementally from the
   ops list (equivalent to `EVENTS_START/END` batching — never per-primitive callbacks across WASM).
7. **Dirty tracking:** store `save_point = undo_stack.len()` like `markSaveLocation()`.
8. **Locks:** keep `locked` as data; enforce in the UI/interaction layer, not in core commands
   (matches Archi and keeps jArchi-oracle parity, since jArchi ignores locks).

---

## 8. Status in Beam (2026-10-13)
Implemented as recommended in §7, in `crates/archimate-core/src/edit.rs`:
- Primitive ops (`InsertItem/RemoveItem`, `InsertObject/RemoveObject`, `InsertConnection/RemoveConnection`,
  `SetBounds`, `SetName`) return their inverse; removals address by id, so indices are captured at apply
  time. A command is one transaction, rolled back as a whole if an op fails.
- `targetConnections` is derived on write (`io.rs`), never stored, so no op has to maintain back-references.
- Commands: `create_element` (default folder per `catalog.rs`), `add_to_view`, `create_connection`
  (validated with `rules::Rules::check`), `set_bounds` (move/resize, one step for many objects),
  `rename`, `delete_from_view`, `delete_from_model`; `undo`/`redo`, save point = `markSaveLocation`.
- **Oracle:** `tests/build-fixture-deletes.ajs` lets real Archi (jArchi `delete()`) delete an element, a
  relationship and a nested diagram object from `basic.archimate`; `tests/edit_oracle.rs` checks Beam
  produces the identical XML tree, that undo restores the original exactly and redo reapplies.
- `targetConnections` lists are stored and maintained by the connection ops (connect order, see
  file-format.md); `InsertConnection` carries the target index so undo restores it.

## 9. Nesting and ARM in Beam (2026-10-14)
- `Op::MoveObject` (reparent, inverse = move back to old parent/index); `Editor::nest(parent, moves,
  relations)` = reparent + ARM in one undo step ("Move"); `create_element`/`add_to_view` take the
  dialog's pick for nesting into an element. ARM logic in `crates/archimate-core/src/arm.rs`
  (`offered_kinds`, `missing_connections`), staged in the same transaction (`commit_staged`: second
  stage computed on the model after the move, like Archi's lazy compound).
- **Oracle:** `tests/build-fixture-nesting.ajs`: into a Group, into an element with a new
  relationship, into an element with an existing unconnected relationship, out onto the view; plus
  the dialog's type list for 9 pairs (`expected/nest-arm-choices.txt`). `tests/nest_oracle.rs`
  compares XML trees (Beam's new ids mapped onto Archi's). A Beam-written nested model loads in Archi
  (`tests/probe-nesting.ajs`).
- Archi preferences are fixed at their defaults (no reverse types, all 11 types nested).
- Not yet: reconnect (and its propagation to other views), views/folders/notes/groups creation.
  Reconnect oracle exists: `tests/fixtures/expected/reconnect-before.archimate` → `reconnect.archimate`
  (§4.3 "Reconnecting a relationship end").

### Properties, documentation, purpose, bendpoints, appearance in Beam (`crates/archimate-core/src/edit.rs`)
- Ops `SetDocumentation`, `SetProperties` (whole list; Archi's New/Remove/Move/Set Property
  commands each change one entry, the resulting list is the same), `SetPurpose`, `SetBendpoints`,
  `SetAttr` (extra attribute, e.g. `fillColor`). Undo labels follow Archi's messages ("New
  Property", "Remove Property", "Set Property Name", "Set Property Value", "Move Property",
  "Create Bendpoint", "Move Bendpoint", "Remove Bendpoint").
- An empty string is stored as unset (EMF does not write `""` defaults): name, documentation,
  purpose, property key and value. Oracle: `tests/build-fixture-properties.ajs` →
  `tests/fixtures/expected/properties-edits.archimate`, checked by `tests/properties_oracle.rs`
  (incl. duplicate keys, empty key, undo/redo back to the original file).
- Bendpoints from an absolute point P: `start = P - a1`, `end = P - a2` with integer centres
  (diagram-model.md §6); the renderer uses the same integer centres, so a bendpoint lands where it
  was dropped (unit test, not oracle-checked against Archi's GUI policy).
- Appearance: the line colour of figures has Archi's "Derive from fill colour" (feature
  `deriveElementLineColor`, on by default: the stored `lineColor` is then ignored; rendering.md §3.2).
