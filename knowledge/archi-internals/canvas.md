# Canvas: zoom, pan, grid, snapping, alignment guides

How Archi's diagram editor zooms, scrolls, draws its grid and snaps figures. Most of this lives in
**GEF Classic / Draw2d**, not in Archi: `sources/gef` is the gef-classic repository at tag `R_3_29`,
which holds exactly the bundles Archi 5.10.0 ships (`org.eclipse.gef_3.26.100`,
`org.eclipse.draw2d_3.23.100`, seen in `C:\Program Files\Archi\plugins`). GEF tags are release
trains, not bundle versions: `R_3_26_1` holds GEF 3.24 (check `META-INF/MANIFEST.MF`).

Paths: `GEF/` = `gef/org.eclipse.gef/src/org/eclipse/gef`, `D2D/` = `gef/org.eclipse.draw2d/src/org/eclipse/draw2d`,
`ED/` = `archi/com.archimatetool.editor/src/com/archimatetool/editor`.

Nothing here is oracle-tested: jArchi cannot drive the GUI tools, so the rules come from the
source. A saved result (bounds after a snapped move) could be compared with Archi by hand.

## 1. Zoom

- Levels (`ED/diagram/AbstractDiagramEditor.java#createActions`): **25, 50, 75, 100, 150, 200, 300, 400,
  600, 800 %**, plus the contributions `FIT_ALL` ("Page"), `FIT_WIDTH`, `FIT_HEIGHT`.
- Zoom in / out (`D2D/zoom/AbstractZoomManager#getNextZoomLevel/getPreviousZoomLevel`): the first level above
  (below) the current zoom, so after a fit at 83 % "in" goes to 100 %. `setZoom` clamps to 25–800 %.
- Keys: `M1+=` zoom in (`M1++` on a German keyboard), `M1+-` zoom out (`gef/org.eclipse.gef/plugin.xml`),
  `M1+0` zoom normal = 100 % (`archi/com.archimatetool.editor/plugin.xml`).
- **Ctrl+wheel** zooms (`AbstractDiagramEditor` sets `MouseWheelZoomHandler` for `SWT.MOD1`), Shift+wheel scrolls
  horizontally (`MouseWheelHorizontalScrollHandler` for `MOD2`). Trackpad pinch zooms too (`PinchZoomGestureHandler`).
- **The point under the mouse stays put** (`D2D/zoom/MouseLocationZoomScrollPolicy`):
  `newView = (mouse + oldView) * newZoom / oldZoom - mouse`; when the mouse is outside the canvas the default
  policy keeps the centre.
- Fit (`AbstractZoomManager#getFitXZoomLevel`): the freeform extent **unioned with 0,0** (so the drawing from the
  origin to its far corner) is fitted into the viewport's client area: `scaleX = available.width / desired.width`,
  page = `min(scaleX, scaleY)`, capped at the maximum zoom.
- Zoom is per editor (per open view) and not saved in the model.

## 2. Panning

`ED/diagram/tools/PanningSelectionExtendedTool` extends GEF's `PanningSelectionTool`: drag with the **middle mouse
button**, or hold **Space** and drag with the left button, to scroll the canvas.

## 3. Grid

Preferences (`ED/preferences/PreferenceInitializer`): `gridSize` **12**, `gridVisible` **false**, `gridSnap`
**true** (snap to grid is on by default even with the grid hidden), `gridShowGuidelines` **true** (= snap to
alignment guides, `SnapToGeometry.PROPERTY_SNAP_ENABLED`). Origin 0,0.

Painting: Archi replaces the grid layer with `GEF/editparts/HierarchicalGridLayer` (`AbstractDiagramEditor` line ~334):
- **minor grid** = a 1 px dot at every grid point (vertical dashed lines, dash 1 / gap `grid - 1`), alpha **70**;
  not drawn below **70 %** zoom;
- **major grid** = solid lines every **10** grid cells, alpha **30**, drawn while `10 * grid * zoom > 5` px;
- colour = the default foreground (black), so the dots are light grey on white.

## 4. Snapping

Which helpers (`ED/diagram/editparts/SnapEditPartAdapter`): ruler guides (rulers are never shown in Archi), then
`SnapToGeometry` if guidelines are on, then `SnapToGrid` if snap is on, chained by `CompoundSnapToHelper`: each helper
gets only the directions the previous ones left open. **Guides win over the grid.** The helper belongs to the
**container** the figure is dropped into (diagram, group or element figure), and both helpers first convert the
rectangle into that container's content-pane coordinates (`makeRelative`). In Archi a child's stored bounds are
relative to its parent's top-left, so: snap in parent-relative model coordinates (zoom divided out).

Holding **Alt** (Ctrl on macOS) switches snapping off for that drag (`AbstractTool.MODIFIER_NO_SNAPPING`).

### 4.1 What snaps

| Operation | Rectangle(s) | Directions |
|---|---|---|
| Move (`GEF/tools/DragEditPartsTracker#snapPoint`) | first the **grabbed figure** (`sourceRectangle`), then the union of all moved figures for what is still open | `HORIZONTAL \| VERTICAL` (location only) |
| Resize (`GEF/tools/ResizeTracker`) | the figure with the new size | the dragged edges (`SOUTH_EAST` for the bottom-right handle) |
| Create by dragging out a size (`GEF/tools/CreationTool#updateTargetRequest`) | the dragged rectangle | `NSEW` |
| Create by a single click, palette or tree drop | — | **not snapped** (`setSnapToEnabled(false)`) |

`ED/diagram/policies/ConstrainedResizableEditPolicy` (figures with a fixed aspect ratio) snaps only an `EAST` resize.

### 4.2 SnapToGrid (`GEF/SnapToGrid#snapRectangle`)

With `rem = Math.IEEEremainder` (nearest multiple, **ties to even**: 6 → 0, 18 → 24 for grid 12):
- `HORIZONTAL`/`WEST`: `x -= rem(x, grid)` (a west resize also widens by the same amount);
- `EAST`: `width -= rem(x + width - 1, grid)` — the **last pixel column** lands on a grid line, so a snapped width
  is `12k + 1` when x is on the grid;
- `VERTICAL`/`NORTH` and `SOUTH` the same for y / height.
It clears every direction it handles, so a later helper never sees them.

### 4.3 SnapToGeometry = alignment guides (`GEF/SnapToGeometry`)

- Candidates: the **visible siblings** in the same container, minus the dragged figures (not minus them for a clone).
  Per sibling three columns and three rows (`populateRowsAndCols`, integer bounds): left `x` (type −1),
  centre `x + (w - 1) / 2` (type 0, integer division), right `x + w - 1` (type 1); the same for y.
- `THRESHOLD = 5.0001` model units. The nearest candidate within it wins.
- A **move** tries the figure's centre against centres first, then its left/top edge, then its right/bottom edge
  (`right - 1`), each against edges of **either** side (a left edge can snap to a right edge). The centre uses
  `(near + far - 1) / 2`, minus 1 more when the width is even (same integer rounding as the entries).
- A **resize** snaps each dragged edge against edges (`right - 1` for EAST/SOUTH).
- Feedback (`GEF/editpolicies/SnapFeedbackPolicy`): a line across the viewport at each matched position,
  `ColorConstants.blue` for geometry (red is for ruler guides), fading in.

## 5. Beam

- Snapping maths: `crates/archimate-core/src/snap.rs` (unit tests), exposed as `ArchiModel.snapMove/snapResize`.
- Canvas (`web/src/main.ts`): zoom levels, keys, Ctrl+wheel with the mouse-location policy, fit, per-view zoom,
  middle-button and Space panning, `Grid ▾` menu (show grid, snap to grid, snap to alignment guides, grid size),
  settings in `localStorage` `beam.canvas` with Archi's defaults. Grid and guides drawn by `web/src/render.ts`.
- The container for a move is the one under the pointer (`containerAt`), as GEF asks the target edit part.
- Resize handles on all eight sides (GEF `ResizableEditPolicy`); each snaps only its own edges.
- Tests: `web/e2e/canvas.spec.ts`.

## 6. Selection and layout commands

**Selection** (`GEF/tools/SelectEditPartTracker`): a press on an unselected figure selects it at once (Shift appends,
Ctrl/⌘ toggles). A press on a selected figure waits for the release, so a multi-selection can be dragged; released
without a drag, no key selects only that figure, Shift makes it the **primary selection** (appended last), Ctrl
deselects it. The primary selection is the last selected figure; GEF draws its handles black.

**Marquee** (`GEF/tools/MarqueeSelectionTool`, Archi `AbstractDiagramEditor#createRootEditPart` with `MarqueeDragTracker`): a
drag on the empty canvas selects every figure **fully inside** (default `BEHAVIOR_NODES_CONTAINED`, nested figures too,
no connections). Ctrl/⌘ toggles, Shift appends, a plain click clears the selection. Archi draws the rectangle
with black/white 3 px dashes (`MarqueeSelectionFigure`).

| Command | Source | Rule |
|---|---|---|
| Align Left/Center/Right/Top/Middle/Bottom | `GEF/ui/actions/AlignmentAction`, `GEF/requests/AlignmentRequest#doPrecisionAlignment` | ≥ 2 figures, dependants (children of selected figures) dropped, **all with the same parent**, primary included. Reference = the primary's bounds, in doubles: left `x = r.x`, right `r.x + r.w - w`, center `r.x + r.w/2 - w/2` (top/bottom/middle alike); converted with `floor(d + 1e-9)` (`PrecisionRectangle.updateInts`) |
| Match Width/Height/Size | `GEF/ui/actions/MatchWidthAction` etc. | every selected figure except the primary gets the primary's width/height; location stays; parents may differ |
| Default Size | `ED/diagram/actions/DefaultEditPartSizeAction` | explicit default size per figure type (`IGraphicalObjectUIProvider.getDefaultSize`): elements 120×55 (preferences), **Functions and Principle 55×55 as ArchiMate shape (type 1)**, Junction 15×15, Grouping and Group 400×140, Note 185×80 (legend 210×320), image 200×150; figures already that size are skipped |
| Bring To Front / Forward, Send Backward / To Back | `ED/diagram/actions/ObjectPositionAction` | one `PositionCommand` per selected figure **in selection order**; `canExecute` checked on the positions before the command (front/forward: not last; back/backward: not first), each move uses the list as the earlier moves left it (`children.move`) |

**Locks do not apply to ArchiMate views.** `DiagramLayoutPolicy`, `DefaultEditPartSizeAction`, `ObjectPositionAction`,
the appearance actions, copy and delete all skip `ILockable.isLocked()` objects, but in Archi 5.10 only the **Canvas
plugin's** classes implement `ILockable` (`ICanvasModelBlock`, `ICanvasModelSticky`, `ICanvasModelImage`,
`ICanvasModelConnection`); no `IDiagramModel*` interface of the ArchiMate model does. The ecore `Lockable` class has
the `locked` attribute, but an ArchiMate figure never carries it.

No default key bindings in Archi for these (`plugin.xml` defines the commands only).

**Beam:** `crates/archimate-core/src/edit/layout.rs` (tests `tests/layout.rs`); menu `Arrange ▾` and the canvas
context menu; beyond Archi: **Distribute Horizontally/Vertically** (≥ 3 figures, one parent, equal gaps, outer two
stay), **arrow keys** move by 1 px (Shift: grid size; in Archi arrows walk the selection), draw.io shortcuts
(Alt+Shift+L/C/R/T/M/B align, Alt+Shift+H/V distribute, Ctrl+Shift+F/B front/back), resize handles on all
eight sides (GEF `ResizableEditPolicy`). Tests: `web/e2e/arrange.spec.ts`.

## 7a. Creation tools: back to Select, or sticky (story 82)

- GEF `AbstractTool` has `FLAG_UNLOAD` set by default; `handleFinished()` then calls `getDomain().loadDefaultTool()`
  (the Select tool) instead of `reactivate()`. `CreationTool` keeps the default (element tools unload); GEF's
  `ConnectionCreationTool` clears it in its constructor, but Archi sets `PROPERTY_UNLOAD_WHEN_FINISHED = true` on every
  connection entry, the Magic Connector and relationship specializations (`ArchimateDiagramEditorPalette`
  `createConnectionCreationToolEntry`, `createArchimateRelationsGroup`, `createSpecializationsGroup`).
- A connection gesture finishes (`STATE_TERMINAL` → `handleButtonUp` → `handleFinished`) on the second click whatever
  happened: created, menu cancelled, nothing valid under the pointer; also on a right-click (`STATE_INVALID`) or focus loss.
  A first click on empty canvas starts nothing and the tool stays.
- `CreateDiagramConnectionCommand.execute` selects the new connection (`selectConnection`, async); `CreationTool`
  selects a new figure (`selectAddedObject`).
- Sticky (`AbstractDiagramEditor.configurePaletteViewer`, mouse listener on the palette): on **mouseDown** over a
  `CreationToolEntry` (element, note, group and connection entries; not the selection tools or the Format Painter)
  `PROPERTY_UNLOAD_WHEN_FINISHED = !shift`, so a plain click clears it; on **mouseDoubleClick** it is set to `false`
  (the Format Painter entry is reset instead). Help text (`view_palette_creation_tools.html`): "Hold the shift key when
  selecting a palette tool or double-click to keep it selected … A single click will clear this option."
- **Beam:** `Tool.sticky` in `web/src/main.ts` (`connectDone`, `setTool`), palette entries and the Connect button pass
  `shiftKey || detail > 1`; a sticky button is marked (`.sticky`). Test: `web/e2e/connect-tool.spec.ts`.

## 7b. Magic Connector (story 90a)

`ED/diagram/tools/MagicConnectionCreationTool` (a GEF `ConnectionCreationTool`, click source then click target; a drag
alone does not finish it) with `MagicConnectionModelFactory` (holds the picked relationship type, element type and a
"swap" flag). Help: `com.archimatetool.help/help/Text/view_magic_connector.html`.

- **Target vetoed** (`setTargetEditPart`): a target that is not an ArchiMate component (Group, Note, plain connection,
  diagram) becomes `null`; so does an ArchiMate target when `ArchimateModelUtils.hasDirectRelationship(source, target)`
  (one is a relationship and the other one of its own ends). A `null` target means "empty space".
- **Concept target** (`createConnection`): a menu with `getValidRelationships(source, target)` (forward), a separator only
  when both lists are non-empty, then `getValidRelationships(target, source)` (reverse). Texts are
  `ArchiLabelProvider.getRelationshipPhrase(type, reverse)` ("Composed of"/"Composed in", "Aggregates"/"Aggregated in",
  "Assigned to"/"Has Assigned", "Realizes"/"Realized by", "Serves"/"Served by", "Accesses"/"Accessed by",
  "Influences"/"Influenced by", "Triggers"/"Triggered by", "Flows to"/"Flows from", "Specializes"/"Specialized by",
  "Associated to"/"Associated from") with the type's icon. A reverse pick swaps the diagram ends in the
  `CreateDiagramArchimateConnectionWithDialogCommand` (`swapSourceAndTargetConcepts`): the connection is created from
  the clicked target to the source, i.e. it is owned by the target figure. The reuse dialog for an existing relationship
  of the same type applies as for any connection.
- **Empty space** (`createElementAndConnection`): parent = the diagram; a Group under the mouse is the parent; any other
  `AbstractBaseEditPart` (a note, a vetoed element) gives its parent container. Default menu (`MAGIC_CONNECTOR_POLARITY`
  false): relationship (`isValidRelationshipStart`) ▸ group ▸ element type, where each type is kept if
  `isValidRelationship(source, IArchimateFactory.create(type), rel)` (a fresh concept: only the source's junction rules
  and the matrix apply). Groups: Strategy, Business, Application, Technology, **Physical**, Motivation, Implementation &
  Migration, Other (`getOtherClasses` Location, Grouping + `getConnectorClasses` Junction). Empty submenus are disposed.
  **Ctrl/⌘** at the click turns it round: group ▸ element ▸ relationship; that menu has **no Physical group**
  (`addElementActions` skips `getPhysicalClasses`, apparently an oversight). Viewpoint: `VIEWPOINTS_HIDE_MAGIC_CONNECTOR_ELEMENTS`
  (default true) hides element types (and relationship types) the view's viewpoint does not allow.
- **Command** "Create Element" (`MagicConnectionCreationTool_6`) = `CreateNewDiagramObjectCommand` (figure from
  `ArchimateDiagramModelFactory`: element named `getDefaultName(type)` — "Business Role", "Course of Action", **"Junction"**
  —, explicit default size, the provider's text alignment: **Grouping `textAlignment="1"`**; bounds `(x, y)` = the click
  point relative to the parent; appended to the parent's children; element into its default folder) +
  `CreateNewConnectionCommand` (relationship without name into Relations, connection appended to the source's
  `sourceConnections`, nested inside the source connection when the source is a relationship). One undo step. The new
  figure is selected and, with `EDIT_NAME_ON_NEW_OBJECT` (default true), its name opened for in-place editing.
- **Oracle** (2026-12-22): `tests/build-fixture-magic-connector.ajs` builds the two private nested commands by reflection
  and runs them on `basic.archimate` (new role, Grouping into a Group, Junction, from a relationship), and writes the menus
  for four sources and five pairs (`magic-connector-menus.txt`); `crates/archimate-core/tests/magic_oracle.rs`.

**Beam:** core `crates/archimate-core/src/magic.rs` (`GROUPS`, `new_target_menu`), `Rules::check_new_target`,
`Rules::valid_start`, command `CreateElementAndConnection` (`edit/magic.rs`); UI `web/src/magic-connector.ts` (menus) and
`magicConnect` in `web/src/main.ts`. Beam's Connect tool is the Magic Connector and Archi's plain Connection tool in one:
a note, an image or a view reference as an end gives a plain line; a Group as target offers the plain line first, then
the new-element menu. Beyond Archi: a drag from the source released over the target (or empty space) finishes the
gesture; the elements-first menu has the Physical group; the type name is shown next to each phrase; a line follows the
pointer while the target is chosen. Not done: Archi's in-place name editing of the new element (Beam selects it).
Palette create uses the same default names now (`ArchiModel.defaultName`; before: "Course Of Action", unnamed Junction).

## 7c. Format Painter (story 90b)

`ED/diagram/tools/FormatPainterTool` (a GEF `AbstractTool`, never unloads: it stays active until another tool),
`FormatPainterInfo` (global singleton), `FormatPainterToolEntry` (palette entry, top of the palette). Help:
`view_format_painter.html`.

- **Pick up** (`handleButtonUp`, button 1, the edit part under the pointer): when empty, `updateWithSourceComponent`
  keeps `component.getCopy()` (a snapshot: later changes to the source do not count, closing the model does not
  matter, it works across views and models) plus the image bytes of an `IIconic` source. The cursor and palette icon
  are tinted with the source's fill colour (connections: line colour; default colour when unset).
- **Paste:** `createCommand(target)` → one `CompoundCommand` "Format Painter" per click, executed only if it holds a
  command (nothing to change: no undo step). Paintable (`isPaintableObject`): figures and connections, **not Junctions,
  not images** (`IDiagramModelImage`). Locked objects are skipped (Canvas plugin only).
- **Clear:** double-click on empty canvas (`handleDoubleClick` on the root edit part) or on the palette entry
  (`AbstractDiagramEditor` palette listener: `FormatPainterInfo.INSTANCE.reset()`).
- **What is copied**, in this order (each an `EObjectFeatureCommand`/`FeatureCommand` that runs only if the value
  differs; `shouldExposeFeature` only restricts junctions, images, view references (no icon colour) and legends):

  | Feature | When | Value |
  |---|---|---|
  | `font`, `fontColor` | always (all are `IFontAttribute`) | source's (unset clears) |
  | `lineColor`, `lineWidth` | always (`ILineObject`) | source's |
  | `borderType` | Note→Note, Group→Group (same EClass) | source's |
  | `textPosition` | figure→figure (`ITextPosition`) | source's |
  | `textAlignment` | always | source's (unset = 2) |
  | `fillColor` | figure→figure | the **drawn** colours are compared (unset = the type's default); if they differ the source's colour is written **explicitly** (a default actor painted onto a component writes `#ffffb5`) |
  | `alpha` | figure→figure | source's |
  | features `lineAlpha`, `lineStyle`, `gradient`, `deriveElementLineColor` | figure→figure | source's or default; `lineStyle` = the source's provider value (solid, dashed for a Grouping) against the **target's** default, so a plain actor onto a Grouping writes `lineStyle="0"` |
  | features `iconVisible`, `iconColor` | target has an icon (ArchiMate figure, view reference; no icon colour for a view reference) | source's |
  | feature `imageSource` | ArchiMate figure → ArchiMate figure | source's |
  | connection `textPosition` (default 1 = middle) | connection→connection | source's |
  | connection `type` (arrow heads, line) | connection→**plain** connection | source's |
  | `imagePath`, `imagePosition` | `IIconic`→`IIconic` | source's; the image bytes are added to the target's archive |

  A feature equal to the target's default is removed (`IFeatures.putString`); a new one is appended. Undo of a
  removal appends it again, so the feature order can change after undo (Archi and Beam alike).
- **Oracle** (2026-12-22): `tests/build-fixture-format-painter.ajs` builds 6 styled sources and 14 targets and calls
  `updateWithSourceComponent` + `createCommand` by reflection; `crates/archimate-core/tests/format_painter_oracle.rs`
  reproduces all 14 (13 change, 1 is empty) with the same XML, undo and redo.

**Beam:** `Editor::copy_format` (snapshot `FormatSource`) and command `PasteFormat` (`edit/format.rs`); UI
`web/src/format-painter.ts` and the **Format Painter** button in the view toolbar (stays active; the picked colour under
its label; double-click on it or on empty canvas clears). Not done: copying an image into another model (Beam has one
model open; the path is copied only when the model has that image).

## 7d. Connection router: Manhattan (story 90f)

- A view's `connectionRouterType` (EInt, default 0 = not written): 0 manual (bendpoints), 2 Manhattan; 1 (shortest
  path) is commented out in `ConnectionRouterAction` and read as manual. Set by "Connection Router ▸ Manual / Manhattan"
  (radio actions in the canvas context menu and the View menu; combo in the view's Properties) =
  `ConnectionRouterTypeCommand` "Connection Router" (`EObjectFeatureCommand`).
- `AbstractDiagramPart.setConnectionRouter`: Manhattan = a plain `ManhattanConnectionRouter` on the connection layer;
  manual = `FanRouter` → `BendpointConnectionRouter`. With Manhattan, bendpoints stay in the file but are not used and
  `DiagramConnectionEditPart.refreshBendpointEditPolicy` removes the bendpoint handles.
- Draw2d `ManhattanConnectionRouter.route`: ends from the anchors as usual (`getStartPoint` = source anchor toward the
  target's reference point); each end's direction = the side of its owner's bounds nearest to the end point
  (`getDirection`: left, then up if ≤, down if ≤, right only if <); then one of four cases (normals orthogonal, parallel
  same way, opposite) adds middle coordinates: the average of the ends, or 10 px out from an end
  (`getSimilarity` = **abs** of the dot product, so negative coordinates flip). `processPositions` turns the alternating
  coordinates into points (`intValue` truncates), keeping **degenerate double points** (a straight horizontal route is
  `start, (mid, y), (mid, y), end`).
- **Reserved rows and columns:** each middle segment takes its row/column in maps kept for the whole view
  (`rowsUsed`, `colsUsed`, by absolute coordinate, not per area); a later connection wanting a taken one moves 2 px
  (+2, −2, +4, …, bounded by its neighbouring segments). So the result depends on the routing order. On a fresh viewer
  that is the order GEF makes the connection edit parts: figures in tree order, each **after the figures nested in it**
  (`addNotify` → `refresh` → `refreshChildren` first), making its source connections, then its target connections,
  each once; a new connection at once makes the connections attached to it. After edits in the GUI, re-routing frees
  and retakes rows, so Archi's own result can depend on the editing history; a reload gives the fresh order.
- **Oracle** (2026-12-22): `tests/build-fixture-manhattan.ajs`, 29 connections (all relative positions, overlap, odd
  sizes, junctions, rounded figures, ignored bendpoints, two connections on one pair, a connection to a connection,
  nesting, three connections sharing a middle row) read from an off-screen viewer →
  `tests/fixtures/expected/manhattan-geometry.txt`; `crates/archimate-core/tests/manhattan_oracle.rs`: all 29 identical.

**Beam:** `crates/archimate-core/src/manhattan.rs` (the port), `view.rs` (`gef_connection_order`, routing when the
view's router is 2), command `SetConnectionRouter` (`edit/router.rs`), canvas context menu "Connection Router ▸ Manual /
Manhattan", no bendpoint handles in Manhattan views (`noBendpoints` in `render.ts`).

## 7e. In-place text editing (story 94)

`ED` = `com.archimatetool.editor/…/diagram`, `GEF` = `org.eclipse.gef`.

- **What starts it** (`GEF/tools/SelectEditPartTracker`): a click without a drag on a part that was already selected sends
  `REQ_DIRECT_EDIT` through `DelayedDirectEditHelper`, which waits for the double-click time and gives up if a key or
  mouse press comes first. A double-click sends `REQ_OPEN`. F2 (`DirectEditAction`) sends `REQ_DIRECT_EDIT` without a location.
- **What the part does** (`performRequest`):

| Part | click on selected | double-click | F2 |
|---|---|---|---|
| Element, Group (`ArchimateElementEditPart`, `GroupEditPart`) | edits if on the text (`didClickTextControl`) | edits on the text, else Properties | edits |
| Connection (`DiagramConnectionEditPart`) | edits if on the label | edits on the label, else Properties | edits |
| Note (`NoteEditPart`) | edits anywhere | Properties | edits |
| View reference | edits the view's name on the text | opens the view | edits |
| Junction (`LeafEditPart`), image | – | Properties | – |

- **The text control** is only as wide as its text (`TextPositionDelegate`, `GridData` not filling).
- **The editor** (`directedit/MultiLineTextDirectEditManager`): the figure's width at the height of its text, the whole
  figure for a note, 100 to 600 px at a connection's label; the figure's font (not zoomed) and alignment; all selected.
  Names are single-line: Enter and Tab commit, typed or pasted line breaks are dropped (not replaced by a space).
  Notes: Ctrl+Enter. Characters XML can't hold are filtered. Losing the focus commits, Esc cancels.
- **New objects:** `CreateDiagramObjectCommand#editNameOfNewObject` and the Magic Connector edit the new figure's name when
  `EDIT_NAME_ON_NEW_OBJECT` is on (default). A drop from the model tree (`AddDiagramArchimateObjectCommand`) does not.
  New folders, elements and views in the tree always open in editing (`TreeEditElementRequest`).
- **Beam** (`web/src/inline-edit.ts`, `name-edit.ts`): the same, except that the font grows with the zoom (never below its
  own size) and that Rename on a junction edits its name in the model tree. References to sketches and canvases are not edited.
  `render.ts` puts the text's box on each figure and label as `data-text`. The midpoint handle of a selected connection
  covers its label: a double-click or a click without a drag on the handle counts for the label.

## 7f. View actions: Paste Special, same type, image, print, full screen (story 90g)

- **Paste Special** (`PasteSpecialAction`, `CopySnapshot.getPasteCommand(…, true)`): preference
  `DIAGRAM_PASTE_SPECIAL_BEHAVIOR` 0 (default) refers to the copied concepts also on a view that shows them; 1 always
  copies. From another model it copies either way. The undo step is "Paste".
- **Select Objects of Same Type** (`SelectSameObjectTypeAction`): the concept's EClass, else the diagram object's own
  class, over everything on the view; does nothing if only one object matches.
- **Copy As Image to Clipboard** (`ExportAsImageToClipboardAction`, M1+M2+C): `DiagramUtils.createImage(model, 1, 10)` at
  the device zoom. The Visualiser has its own action on the same key (`CopyZestViewAsImageToClipboardAction`).
- **Print** (`PrintDiagramAction`): `PrintModeDialog` (Tiled is preselected), then the system's printer dialog, then
  Draw2d's `PrintFigureOperation`: tiled = scale printer dpi / display dpi, else fitted; pages row by row from the figure's
  top left. Browsers break pages only downwards, so Beam (`print-view.ts`) makes one picture per page itself.
- **Full Screen** (`FullScreenAction`, F11): the editor in a maximised shell with a floating palette; Esc or F11 closes.

## 7g. Drop from the model tree (story 98)

`ED/diagram/policies/ArchimateDNDEditPolicy.getDropCommand`, one compound command "Add Elements":

1. **Gather** (`getElementsToAdd`), in the tree's order, each once: elements; relationships with the elements at their
   ends that the view does not show; other views. A relationship to or from a relationship only counts if the view shows
   that one by a connection that is not hidden by nesting. A relationship from an element to itself needs two figures and
   adds the element until there are two. Folders, the model and the view itself add nothing.
2. **Figures**: elements, then view references (120 x 55), at x += 150; beyond 400 px a new row, y += 100.
3. **Dropped relationships** between all pairs of figures the view already showed, where not drawn yet.
4. **Relationships of everything added** (step 2 elements, step 3 connections) to what the view showed and to each other;
   with the copy key held (Ctrl, Alt on a Mac) only the dropped relationships.
5. **Into an element figure**: `CreateNestedArchimateConnectionsWithDialogCommand` with all the new figures (§ ARM); it
   runs after the other commands, so it adds no connection twice.

`getAllRelationshipsForConcept` and `findDiagramModelObjectsForElement` go through `HashSet`s, so the order of the new
connections changes from run to run. **Beam** (`edit/drop.rs`) uses the model's order. Oracle: the policy on 19 views
(`tests/build-fixture-tree-drop.ajs`), compared without that order. Archi leaves the selection alone after a drop; Beam
selects what was added.

## 7h. New connection where a relationship exists (story 99)

`CreateDiagramArchimateConnectionWithDialogCommand.execute` (palette relation tools and Magic Connector) looks for
relationships of the chosen type from source to target concept (`getExistingRelationshipsOfType`, exactly this
direction) and opens `ChooseRelationDialog`: a list (name or default name, plus the specialization in brackets), "Select"
(OK) and "New" (Cancel, so Esc also creates a new one). **Beam** (`reuse-relationship.ts`): the same, but Esc creates nothing.

## 7. Equal spacing (Beam only)

Not in Archi; modelled on draw.io and Figma. While **moving**, after Archi's alignment guides and before the grid:
along each axis still open, the figure's row (column) is the set of siblings overlapping it across that axis.
Candidates: its gap to the nearest neighbour equals a gap between two consecutive siblings of the row, on either
side; or it sits exactly between its two neighbours (`floor` of half the free space). The nearest candidate within
`THRESHOLD` (5) wins. Markers: a line with end ticks and the distance for each equal gap (magenta). Setting "Snap to
Equal Spacing" in the Grid menu, on by default. Code: `snap.rs` `equal_spacing`; tests there and in `canvas.spec.ts`.
