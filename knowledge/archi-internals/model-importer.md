# Archi Model Importer ("Import Model…", merge one model into another)

Reference: Archi `release_5.10.0`. All paths are relative to `sources/`.
Abbreviations: `MI = archi/com.archimatetool.modelimporter/src/com/archimatetool/modelimporter`,
`ED = archi/com.archimatetool.editor/src/com/archimatetool/editor`,
`MODEL = archi/com.archimatetool.model/src/com/archimatetool/model`, `ECORE = archi/com.archimatetool.model/model/archimate.ecore`.
Tests: `archi/tests/com.archimatetool.modelimporter.tests/src/com/archimatetool/modelimporter/ModelImporterTests.java`.
Users: the GUI wizard (`MI/ImportModelHandler.java`), the CSV import ([csv-format.md](csv-format.md) §4), and jArchi
(`getCommand(...)` is public for scripts, `MI/ModelImporter.java:97-111`). §9 lists what the oracle has *verified*.

## 1. Options and entry points

| Flag | Default | Meaning | Source |
|---|---|---|---|
| `update` | false (pref `ImporterUpdate`) | overwrite existing target objects (concepts, sub-folders, views, profiles) and move them to the imported folder | `MI/ModelImporter.java:58, 189-195` |
| `updateAll` | false (pref `ImporterUpdateAll`) | also overwrite the **model** (name, purpose, properties, features) and **top-level folders**; setting it forces `update = true` | `:59, 207-212` |
| `updateFolderStructure` | **true**, no UI | when false, an object that already has a parent stays where it is | `:60, 218-224` |
| show status dialog | true | GUI only | `MI/PreferenceInitializer.java:91-93` |

In the wizard, *"Update model information and top-level folders"* is enabled only when *"Update existing objects and folders"* is
checked (`MI/ImportModelPage.java:150-153`). The CSV import uses `setUpdateAll(true)`.

GUI flow (`MI/ImportModelHandler.java:57-111`): pick a file → `doImport(file, target)` → loads the file with
`IEditorModelManager.load` (compatibility handlers run, no editor opens; a missing file gives `ModelImporter_2` *"File does not exist: {0}"*,
`ModelImporter.java:113-119`) → runs **one** command on the target's command stack (label `ModelImporter_1` *"Import Model"*,
**one undo step**) → runs `ModelChecker.checkAll()` on the target. On checker errors the checker dialog is shown, otherwise the
status dialog (if enabled). Exceptions → error dialog *"Import Model"* with `ex.getMessage()`.

## 2. Algorithm (`getCommand`, `MI/ModelImporter.java:121-176`)

All decisions are made while the command is **built**. Most actual mutations happen when the compound command executes, in
the order the sub-commands were added. Commands whose `canExecute()` is false are never added (`addCommand`, `:237-241`).

1. Matcher = `DefaultObjectMatcher(target)` (`MI/DefaultObjectMatcher.java:23-57`): a `HashMap` key → object over
   `target.eAllContents()` (everything, including diagram objects and connections). Key:
   - `IProfile` → `conceptType + name.toLowerCase()` (**profiles match by type + case-insensitive name, never by ID**);
   - other `IIdentifier` → `id`;
   - else not indexed.
   Later `put`s overwrite earlier ones. Every object created by the importer is added (`cloneObject`, `:287-288`).
2. If `updateAll`: `updateObject(importedModel, targetModel)` + log `ModelImporter_3` *"Model synchronized: '{0}'"*.
3. Walk `importedModel.eAllContents()` and dispatch by type: `IFolder` → FolderImporter, `IArchimateConcept` →
   ConceptImporter, `IDiagramModel` → ViewImporter, `IProfile` → ProfileImporter (`:145-164`). Everything else (diagram children,
   properties, bounds…) is skipped here; diagram children are handled by the ViewImporter.
4. If at least one command was added: append `SetArchimateReconnectionCommand` (§5) (`:166-173`).

### Traversal order
`eAllContents` is a pre-order walk over containment features in EMF feature order (`ECORE`):
- `ArchimateModel`: `folders` → `features` → `properties` → `metadata` → **`profiles` last** (`ECORE:177-207`).
- `Folder` (supertypes ArchimateModelObject, FolderContainer, Documentable, Properties): `features` → **sub-`folders`** →
  `properties` → **`elements`**. So **a folder's sub-folders and their whole content come before the folder's own elements**.
- Diagram objects: `features` → `sourceConnections` → `bounds` → `children`.
Consequences: folders are always imported before their contents, views come in Views-folder tree order, and **profiles are
imported after all concepts**. That's why the concepts' profile links are fixed up lazily at execute time (§3).

### Matching and errors (`findObjectInTargetModel`, `:248-263`)
A match whose `eClass` differs from the imported object's EClass throws `ImportException`
*"Found object with same id but different class: " + eObject* (EMF `toString`, not localised) and aborts the import. Example: the
same ID is a BusinessActor in one model and a BusinessRole in the other.

### Generic update (`updateObject`, `:296-329`)
- Every **changeable, non-derived, non-ID `EAttribute`** of the imported object's class →
  `EObjectFeatureCommand(target, feature, importedValue)`. It is added only if the values differ (`Objects.equals`,
  `ED/model/commands/EObjectFeatureCommand.java:46-48`). Skipped: `imagePath`, model `file`, model `version` (`:75-79`).
  This covers name, documentation, purpose, folder `type`, access type, influence strength, association `directed`, junction `type`,
  view `viewpoint` and `connectionRouterType`, profile `name`, `conceptType`, `specialization`, …
- Properties: `UpdatePropertiesCommand` **replaces the whole list** with copies of the imported properties, unless they are already
  `EcoreUtil.equals` (`:352-386`). So properties that only exist in the target are **removed** on update.
- Features (`IFeatures`): same replace-all semantics (`:388-422`).

### Clone (`cloneObject`, `:269-291`)
- `ICloneable` (concepts, views, diagram objects, connections, profiles) → `getCopy()` (an `EcoreUtil.copy` with a new ID; views,
  groups and ArchiMate objects drop their children; connections drop their ends; relationships drop source and target;
  `MODEL/impl/*#getCopy`). Then profiles are cleared (they are set later).
- Otherwise (folders) → `EcoreUtil.create(eClass)` + `updateObject` (attributes, properties, features; **no children**).
- Then **`setId(importedId)`**: the clone keeps the imported ID. Then it is registered in the matcher.

## 3. Concepts (`MI/ConceptImporter.java:34-86`)
| Situation | Action | Log |
|---|---|---|
| no match | clone (new concept, same ID) | `ConceptImporter_0/1` *"Element added: '{0}'"* / *"Relationship added: '{0}'"* |
| match, `update` | `updateObject` (attributes, properties, features) | `_2/_3` *"Element synchronized…"* / *"Relationship synchronized…"* |
| match, no `update` | nothing | `_4/_5` *"Element not updated…"* / *"Relationship not updated…"* |

Then, **only if `update` or newly created**:
1. Relationships: `setRelationshipEnds` (`:74-86`). Imported source and target are looked up in the target. If missing, they are
   **imported recursively right now** (out of traversal order; they are imported again, and logged again, when the traversal reaches
   them). `SetRelationshipEndsCommand` sets both ends (skipped when unchanged).
2. `addToParentFolder` (§4).
3. `UpdateProfilesCommand` (`:96-156`): at execute time, clears the target's profiles and adds, for each imported profile, the target profile
   that matches by **type + lowercase name**. Unresolvable ones are logged to the Eclipse error log and skipped. It is added only if the lists
   differ by `EcoreUtil.equals` (imported profiles vs old target profiles). Because of the cross-model comparison this is
   usually true whenever the concept has profiles.

The importer **never deletes** concepts, folders, views or profiles that exist only in the target.

## 4. Folder placement
`AbstractImporter.addToParentFolder` (`MI/AbstractImporter.java:85-113`), used for concepts and views:
- If the target object already has a container and `updateFolderStructure` is false → leave it.
- The imported parent is a **user folder** (`type == USER`) → find the matching target folder by ID and add the object to it
  (`AddObjectCommand`: appended at the end; no-op if already there; undo restores the old index). If that folder isn't found:
  for a relationship, nothing happens (it can be reached through `setRelationshipEnds` before its folder is imported), otherwise
  `ImportException("Target parent folder was null")`.
- The imported parent is a **top-level folder** → `target.getDefaultFolderForObject(obj)` (the target's top-level folder of that type).
Since `updateFolderStructure` is always true in practice, **every updated object is moved** to the folder that matches the imported
model (top-level folders are matched by type, user folders by ID).

Folders (`MI/FolderImporter.java:26-102`):
- ID match → it's an existing folder.
- No ID match, but the target has a **top-level folder of the same `type`** → use that (the imported top-level folders map onto the target's
  by type, whatever their IDs). A user folder has type USER, and `getFolder(USER)` returns null, so it doesn't reach this branch.
- Otherwise clone → *"Folder added: '{0}'"* (`FolderImporter_0`).
- Update: a user folder with `update`, or a top-level folder with `updateAll` → `updateObject` (name, documentation, type, properties, features)
  → *"Folder synchronized: '{0}'"* (`_1`). A user folder without update → *"Folder not updated: '{0}'"* (`_2`). Top-level folders without
  `updateAll` aren't logged.
- User folders that are new, or any user folder when `update` is on, are (re)parented (`AddFolderCommand`, `:72-94, 108-150`): imported parent is
  a user folder → the matching target folder by ID (missing → `ImportException("Target parent folder was null")`); otherwise the target's
  top-level folder of the same type. They are appended at the end of `parent.folders`.

## 5. Views (`MI/ViewImporter.java`)
`importView` (`:47-72`):
| Situation | Action | Log |
|---|---|---|
| no match | clone the view (no children), `createChildren`, `addToParentFolder` | `ViewImporter_0` *"View added: '{0}'"* |
| match, `update` | `updateObject`, `createChildren`, `addToParentFolder` | `_1` *"View synchronized: '{0}'"* |
| match, no `update` | nothing (children untouched) | `_3` *"View not updated: '{0}'"* |

`createChildren` (`:77-110`) **replaces the view's whole content**:
- Recursively clones every diagram object (same IDs as in the imported model), sets each ArchiMate object's concept to the target concept with
  that ID (`setArchimateConcept`, `:159-168`; missing → `ImportException("Could not find concept in target: " + componentId)`), and copies
  image bytes for image providers (`importImageBytes`, `AbstractImporter.java:118-126`, the archive path is re-mapped).
- `SetViewChildrenCommand` (`:175-239`): execute = `view.children.clear(); addAll(newChildren)`. The old diagram objects of an updated
  view are **discarded** (not merged), together with their connections. On first execute, diagram-model references that still point into
  the imported model are re-pointed to the target view with the same ID (errors go to the Eclipse log only).
- Connections (`createConnections`, `:116-154`): every connection in `importedView.eAllContents()` is cloned into a `Hashtable`
  (iteration order unspecified). Ends are resolved through the matcher, which by now holds the new clones:
  *"Could not find source component: "* / *"Could not find target component: "* + id (`ImportException`). ArchiMate connections:
  the relationship is set first, then `ArchimateConnectionCommand` connects at execute time. **Connecting calls
  `DiagramModelArchimateConnection.reconnect()`, which overwrites the relationship's ends with the nodes' concepts**
  (`MODEL/impl/DiagramModelArchimateConnection.java:90-101`). When that changes a relationship, it is logged as a warning
  `ViewImporter_2` *"Relationship '{0}' now connects '{1}' to '{2}'"* and undone or redone correctly. This happens **even when `update`
  is off**, for newly added views. Plain connections are connected immediately (they are new objects, not yet in the model).
  Each object's `sourceConnections` order therefore depends on `Hashtable` iteration. Don't rely on it.

### Post-pass `SetArchimateReconnectionCommand` (`MI/ModelImporter.java:428-522`)
Added whenever anything changed (even with `update` off). At execute time it walks **all** ArchiMate connections in the target model.
If a connection's source (target) node's concept is no longer the relationship's source (target), it reconnects to the **first**
diagram component in the same view that shows the new end (`DiagramModelUtils.findDiagramModelComponentsForArchimateConcept`), with warning
`ModelImporter_4` / `_6` *"Connection source|target of '{0}' changed in View '{1}'"*. If there is none, it deletes the connection
(`DiagramCommandFactory.createDeleteDiagramConnectionCommand`) with warning `ModelImporter_5` *"Connection '{0}' removed from View '{1}'"*.
If both ends are wrong, both checks add commands.

## 6. Profiles (`MI/ProfileImporter.java:26-70`)
- Match by **concept type + lowercase name**. No match → clone (keeps the imported profile's ID), add to `target.profiles`
  (`AddListMemberCommand`, appended), copy the image → *"Specialization added: '{0}'"* (`ProfileImporter_1`).
- Match + `update` → `updateObject` (can change the name's case, `conceptType`, `specialization`; properties and features) + image copy →
  *"Specialization synchronized: '{0}'"* (`_2`).
- Otherwise → *"Specialization not updated: '{0}'"* (`_0`).
- Duplicate-name cleanup (`UnduplicateProfileNamesCommand`) exists but is disabled (`:170-172, 529-557`).

### CSV corner case: two objects with one ID
The CSV importer can hand the ModelImporter a copy that contains **two relationships with the same ID** (the original and a re-ended
replacement; see csv-format.md §4.4). Both match the same target relationship by ID. The original comes first in traversal (folder
elements before the appended replacement), so the replacement is processed last and wins: its name, documentation and attributes
(type-specific ones reset to defaults unless properties.csv sets them), its ends, its properties (**only** the
properties.csv rows for that ID; all other properties of the relationship are removed), and its parent. Its parent is the
top-level Relations folder, so the relationship is **moved out of any sub-folder**.

## 7. Status messages
`StatusMessage.getMessage()` = level text + `" "` + `NLS.bind(message, labels)` (`MI/StatusMessage.java:143-159`). The level text is
`[Info]` or `[Warn]` (`MI/messages.properties:38-39`). The labels come from `ArchiLabelProvider.getLabel` (the name, or the default
name when blank). `NLS.bind` turns `''` into `'`. The dialog lists all messages in creation order (that is, **command-building
order**, not execution order; the `ViewImporter_2` and reconnection warnings are added during execution and come after) and shows
*"Nothing updated."* when empty (`MI/StatusDialog.java:112-113`). Full message list: `MI/messages.properties:1-43`.

## 8. Notes for a Rust implementation
- Build a key index over the target: ID → object, plus a profile index keyed by (concept type, lowercase name).
- Visit the imported model in the containment order above (sub-folders before elements, profiles last), producing one undoable
  transaction. Mirror "build, then execute" where order matters: relationship ends before folder moves before profile links;
  view children replaced wholesale; the reconnection pass last.
- `update` = overwrite attributes, replace property and feature lists, move to the imported folder. `updateAll` adds the model
  itself and the top-level folders (matched by type).
- Never delete target-only objects, except connections removed by the reconnection pass and the old children of updated views.
- Errors abort with nothing applied: class mismatch on the same ID, missing parent folder, unresolved concept or connection end.

## 9. Verified with the oracle (2026-10-14, Archi 5.10.0, `--importModel`)
Fixtures: `tests/fixtures/exchange/merge-source.archimate` (copy of basic, same ids, built by
`tests/build-fixture-merge-source.ajs`), `merge-into-basic{,-update,-updateall}.archimate`, `merge-notation-into-basic.archimate`.
- **Default (no update):** only new objects arrive: the new user folder "Payments" (containing **only** the new element; the
  existing "Order Record" that the source moved there stays put), the new element with its profile (profile appended after
  `<purpose>`), the new relationship (appended to Relations), and the new view inside its new Views sub-folder. Rename,
  documentation change, property change, the extra diagram object in the existing view and the model purpose are **not** applied.
  New sub-folders are inserted **before** the folder's elements (EMF feature order `folders` before `elements`).
- **`--importModel.update`:** the result equals the source model except (a) the element deleted in the source is still there
  (never deletes), (b) the model purpose stays the target's, (c) connection order (below). The moved element really moves to
  the user folder; the existing view's children are replaced, so they now include the new diagram object.
- **`--importModel.updateAll`:** like update, plus the model purpose (name, documentation, properties) from the source.
- **Non-deterministic connection order:** after update, `sourceConnection` order and `targetConnections` order of the
  re-created view differ **between identical runs** (3 runs, 2 different outputs; `Hashtable` in `ViewImporter.createConnections`).
  Oracle tests must compare these per object as sets.
- **Unrelated model (notation into basic):** everything is appended to the matching top-level folders and the Views folder
  (24 + 114 = 138 `<element>`s). Target name, id, properties and purpose unchanged; no status output on the CLI (only
  `[Model Import] Model Imported!`).
- **Images** (2026-12-24, `merge-images-into-basic.archimate`): merging an archive with `update` keeps the entry names of the
  images (`images/<uuid>.png`) when the target has neither the name nor the bytes, on figures, image objects and profiles.
  From the source (`ArchiveManager.addByteContentEntry`): the same bytes keep the target's entry, a name that is taken by
  other bytes gets a new one. An imported object without an image leaves the target's `imagePath` as it is.

## 10. Beam

`importer.rs` does this walk on flat lists (`importer/tree.rs`). Where Archi's result would be broken, Beam differs:
- a figure or connection whose id is used elsewhere in the target gets a new id (Archi: two objects with one id);
- a connection that hangs on one the reconnection pass removes goes with it;
- sketches and canvases are passed over (Archi imports every `IDiagramModel`; backlog 156).

With a review (`import_review.rs`, backlog 61) what cannot come in is left out and told instead of ending the import, and
relationships are checked against Archi's rules, which the Model Importer does not do. A profile that is matched by nothing but
has the id of another one here (a renamed specialization in a copy of the model) gets a new id; Archi writes the id twice, and
the concepts of both then point at the first.
