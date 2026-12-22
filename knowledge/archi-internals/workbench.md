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
