# Workbench: editor tabs and the model tree's Expand / Collapse

Paths: `ED/` = `archi/com.archimatetool.editor/src/com/archimatetool/editor`.

## 1. Archi's editor area (Eclipse workbench)

- Every view opens in its own **diagram editor**, a tab in the Eclipse editor area
  (`ED/ui/services/EditorManager.openDiagramEditor`: a `DiagramEditorInput` per diagram, opened
  with `page.openEditor`). Opening a view that is already open activates its editor instead of
  opening a second one (Eclipse finds an open editor with an equal input).
- Archi **closes the editor of a diagram that goes away**: `DeleteDiagramModelCommand.execute`
  calls `EditorManager.closeDiagramEditor` "in case user performs an Undo"; the undo of
  `NewDiagramCommand` and of Generate View (`GenerateViewCommand`) close it too; closing a model
  closes all its editors (`EditorModelManager` → `closeDiagramEditors`). Undo does not reopen it.
- The rest is Eclipse platform behaviour (not in the cloned sources): tabs can be closed (×,
  middle click, Close / Close Others / Close All), reordered and dragged to an edge of the editor
  area to split it; each editor keeps its own zoom, scroll position and selection; the
  Properties view shows the selection of the active part. The Visualiser is a *view* (a separate
  panel), not an editor.

## 2. Beam (`web/src/editor-tabs.ts`, `web/src/main.ts`)

- Views and the **Visualiser are tabs of equal rank** (the user's wish; Archi keeps the
  Visualiser in a separate panel). One Visualiser tab at most; closed, it comes back from the
  tab strip's ▾ menu or "Show in Visualiser".
- Open, activate, close as in Archi: an open view is activated, not opened twice; the tabs of
  deleted views close (also after undo of a new or generated view). Each tab keeps zoom, scroll
  and selection. Closing the active tab activates the tab used before it (Eclipse's order).
- **Split into two panes**, side by side or stacked (tab menu "Split Right / Split Down", or drag
  a tab or a view from the model tree to an outer quarter of a pane). Two panes are enough to
  compare; Eclipse allows more. The same view may be open in both panes ("Open on Other Side
  Too"; Eclipse's "Toggle Split Editor" shows one editor twice).
- **One live canvas.** Only the active pane has the editable canvas (one DOM element that
  moves); a view in the other pane is drawn as a static picture with its own zoom, scroll and
  selection, updated on every model change, and becomes the live canvas on the first click.
  Reason: the canvas code keeps one view's state (selection, drag, tool) in module variables;
  Eclipse too has exactly one active editor.
- The view toolbar stays in place and is greyed while the Visualiser (or nothing) is active, so
  the tab strips below it never jump.

## 3. Model tree: Expand / Collapse (`ED/views/tree/TreeModelView.java`)

- Actions `fActionExpandSelected` ("Expand") and `fActionCollapseSelected` ("Collapse"), lines
  327–368: for each selected node, `expandToLevel(o, ALL_LEVELS)` / `collapseToLevel(o,
  ALL_LEVELS)`, i.e. the whole branch below it.
- Context menu (lines 465–480): "Expand" only when the node or a folder below it is still
  closed (`hasExpandableNodes`, lines 643–655), "Collapse" only when the node is open.
- Keys: bound to the workbench commands `NAVIGATE_EXPAND_ALL` and `NAVIGATE_COLLAPSE_ALL`
  (lines 371–372), whose Eclipse default keys are Ctrl+Numpad* and Ctrl+Shift+Numpad/.
- Archi keeps the expanded folders across refreshes (`refreshTreePreservingExpandedNodes`).

Beam: the same "Expand" / "Collapse" on folders and on the model (whole tree), shown greyed
instead of left out; the same keys for the inspected folder or the model; plus **Expand All /
Collapse All** buttons above the tree and Alt+click on a folder for its branch. The tree keeps
its open folders across rebuilds; a fully collapsed tree stays collapsed (it used to reopen the
small folders, because "nothing open" was taken for "first build").

## 4. Model tree: Delete (`ED/views/tree/actions/DeleteAction`, `commands/DeleteCommandHandler`)

- Delete in the tree deletes **from the model** (global action `ActionFactory.DELETE` →
  `DeleteAction`, `TreeModelView.registerGlobalActions`). Deletable (`canDelete`): concepts, views
  and **user** folders; the model and top-level folders are skipped, and the action is enabled when
  at least one selected object is deletable.
- It always asks (`MessageDialog.openQuestion`, Yes/No, title "Delete"):
  - when something is referenced in a view (`hasDiagramReferences`: a selected concept, or one in a
    selected folder, is on a view; a selected view has a view reference to it): "One or more of the
    elements you have selected is referenced in one or more Views." + "Are you sure you want to
    delete the selected element(s)?";
  - otherwise "Are you sure you want to delete the selected element(s)?" because
    `SHOW_WARNING_ON_DELETE_FROM_TREE` is on by default (`PreferenceInitializer`).
  Archi only checks the selected concepts, not the relationships the delete takes along.
- What goes (`getObjectsToDelete`): the selection, folder contents (recursively), every relationship
  of each concept (recursively: relationships on relationships), every diagram component showing a
  concept (`getReferencingDiagramComponents`), and every view reference to a deleted view. All in
  one `DeleteElementsCompoundCommand` per model (label "Delete Elements" for more than one command).
- Afterwards the row **before** the first selected one is selected (its previous sibling, else its
  parent folder; `findObjectToSelectAfterDeletion`).
- jArchi's `delete()` does the same per object (`ArchimateConceptProxy`, `DiagramModelProxy`: view
  references first; `FolderProxy`: user folders only, children first), and deleting is
  order-independent, so a sequence of jArchi deletes is the oracle for one tree Delete
  (`tests/build-fixture-tree-delete.ajs` → `tests/fixtures/expected/tree-delete*.archimate`,
  checked by `crates/archimate-core/tests/tree_oracle.rs`).

Beam (story 93): `Command::DeleteModelObjects { ids }` (`edit/structure.rs`) builds the same set in
one transaction (label "Delete"); a figure or connection that both shows a deleted concept and is
attached to a deleted view reference is removed once. `Editor::views_referencing` lists the views
for the question, which Beam names (an improvement: Archi's text does not say which views). The
tree takes the key only while it has the focus (`#tree`/`#results` are focusable); on the canvas
Delete stays "Delete from View". The tree menu's Delete View / Delete Folder / Delete from Model
became one **Delete** (Del) for the whole selection, as Archi's.

## 5. Model tree: order and labels (`ED/views/tree/TreeModelViewer`)

- **Order:** a `ViewerComparator(Collator.getInstance())` (default locale). `category`: folders 0,
  everything else 1, so folders come first. Two folders compare 0 unless both are **user** folders,
  so the top-level folders keep the model's order. Otherwise the labels compare with the Collator
  (or `AlphanumericComparator` when `TREE_ALPHANUMERIC_SORT` is set; default off). The label is the
  ancestor folder's label-expression text (`getAncestorFolderRenderText`) or
  `ArchiLabelProvider.getLabelNormalised` (name, else the type's default name; line breaks → one
  space). A relationship's " (source - target)" is **not** part of the sort key. JFace sorts with
  `Arrays.sort`, which is stable: equal labels keep the model's order.
- **Java's Collator vs the browser:** Java's default rules make white space (`' '`, NBSP, the
  U+2000 spaces, tab, CR, LF) and dashes (`-`, soft hyphen, U+2010–2015, minus) ignorable at the
  first level: "Order Service" sorts as "OrderService", i.e. after "Orders", and "  two spaces"
  sorts under T. `Intl.Collator` (ICU) does not ignore them ("Order Service" before "Orders").
  Other punctuation sorts before digits in both, in nearly the same order (`_ ( #` …). Case and
  accents are later levels in both (`ab < aB < Ab`, `alpha < Alpha < Älpha`, `ss < ß`). Verified
  with `tests/build-fixture-tree-order.ajs` (Java's Collator in Archi's JVM, English and German give
  the same order for these names).
- **Labels** (`ModelTreeViewerLabelProvider.getText`): label-expression text, else the normalised
  name or default name ("Serving relation", "Business Actor", "View", "Folder"); relationships add
  `" (" + label(source) + " - " + label(target) + ")"` with the ends' plain labels (no label
  expressions); the model gets a leading `*` when dirty.
- **Fonts** (`getFont`): a concept that no diagram references (`DiagramModelUtils
  .isArchimateConceptReferencedInDiagrams`) is italic when `HIGHLIGHT_UNUSED_ELEMENTS_IN_MODEL_TREE`
  is on (default); search matches are bold (bold italic when unused). Views and folders never.

Beam (story 103): `archimate_core::tree::model_tree` builds the rows with `label`, `ends` and
`unused`; the UI sorts with `web/src/tree-model.ts` (`Collation`: compares without white space and
dashes first, then accents, then the count of ignored characters, then case, with `Intl.Collator`
in the UI language). Checked against Java's order in `web/unit/tree-model.test.mjs`; one known
difference: Java's second level weighs accents and the ignored characters together ("Äb" between
"a b" and "a-b"), Beam puts accents first. The tree is rebuilt after every change, so italics follow
"add to view" and "delete from view" at once.

## 6. Model tree: several rows, Cut/Paste, keys

- The tree is `SWT.MULTI`: Ctrl+click toggles, Shift+click selects the range, Shift+arrows extend;
  every action takes the whole selection.
- **Drag and drop** (`TreeModelViewerDragDropHandler`): onto a folder only. The drop is refused as a
  whole (no drop feedback) unless every dragged object has the same top-level folder as the target
  (`hasCommonAncestorFolder`), is not the target, and is not a folder above the target
  (`canDropObject`). Objects already in the target are skipped. One `MoveFolderCommand` /
  `MoveObjectCommand` per object (remove, then **append** to the new folder's list); label
  "Move Elements" for more than one, else "Move Folder" / "Move Element".
- **Cut / Paste** (`CutAction`, `PasteAction`, `TreeModelCutAndPaste`): Cut remembers the selected
  concepts, views and user folders (nothing changes yet). Paste needs a folder as the **first**
  selected object and checks each cut object on its own (same model, not already in that folder,
  same top-level folder, a folder not into itself or below), skipping the others. Afterwards the
  cut list is cleared and the folder is expanded. Copying something else replaces the local
  clipboard, which disables Paste.
- **Keys:** Enter and double-click (`handleOpenAction`) open the selected views and, when anything
  else is selected, show the Properties view (without focusing it); F2 renames in place
  (`RenameAction`, one object); Delete deletes (§4); Ctrl+X / Ctrl+V cut and paste. The tree has no
  Copy (it has Duplicate).

Beam (story 102): `web/src/tree-select.ts` (selection, visible rows, range, arrows, Home/End,
Ctrl+A), `web/src/tree-actions.ts` (drag, Cut/Paste, keys), core `Command::MoveItemsToFolder`
(skips what Paste skips; refused when nothing is left; oracle `tests/build-fixture-tree-move.ajs`).
Deviations: a single click on a view row still opens it (Beam's habit since 0.1; Enter does too);
cut rows are shown dimmed (Archi shows nothing); a canvas copy does not clear the tree's cut list.
The drag data (`application/x-beam-tree-item`) is the JSON list of all dragged ids, for the canvas
drop of several elements (story 98).
