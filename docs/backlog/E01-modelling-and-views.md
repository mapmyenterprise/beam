# E1 · Modelling and editing on views (Archi parity)

**Goal:** everything a modeller does on an ArchiMate view in Archi works in Beam, gives the same file
as Archi, and adds what modern drawing tools offer (draw.io, Figma). The rules come from Archi's
source and are checked against real Archi (oracle).

**Status:** done for everyday modelling. What is left are a few gaps and one open decision (39).

## Open

### 90 · Archi parity: the remaining editor actions · F · P2 · [ ]
- **Why:** compared on 2026-10-16 with Archi's action classes (`editor/diagram/actions`,
  `views/tree/actions`, `diagram/tools`); these exist in Archi and not yet in Beam.
- **Acceptance (one commit each, oracle where the file changes):**
  - ~~**Magic Connector**~~ (90a, done 2026-12-22, see "Done").
  - ~~**Format Painter**~~ (90b, done 2026-12-22, see "Done").
  - **Find / Replace** in names, documentation and properties (`FindReplaceAction`).
  - **Duplicate** elements and views from the tree (`DuplicateAction`). **Sort folder: dropped**
    (decided 2026-12-22, following Archi 5.10): `views/tree/actions/SortFolderAction.java` is never
    instantiated, so Archi has no Sort action; its tree is sorted only on screen (`TreeModelViewer`
    comparator), which story 103 brings to Beam.
  - ~~Appearance not in the inspector yet: font (face, size, style), line width, opacity and outline
    opacity, gradient, border colour, reset aspect ratio of images.~~ (done 2026-12-22, 90e)
  - ~~**Connection router** per view~~ (90f, done 2026-12-22, see "Done"); **Select same type**;
    **Paste Special**; **copy view as image to the clipboard**; **Print**; full screen.
  - **Specializations Manager** (`ProfilesManagerDialog`): see 14 in E6.
- **Parity audit 2026-12-22** (`docs/architecture/parity-audit-2026-12-22.md`): 90e must also *render* font, line width, alpha, outline alpha and gradient (`RenderNode` has no such fields, `render.ts` uses a fixed font) and take the figure line style (`lineStyle`, `LineSection2`); 90g also covers the Visualiser's Copy As Image to Clipboard (`zest/CopyZestViewAsImageToClipboardAction`).

### 39 · Archi Sketch and Canvas views: show and edit, or out of scope · F · P3 · [?]
- **Why:** Archi's Sketch views and the Canvas plugin (blocks, stickies, images, connections; the
  only lockable objects in Archi, `ILockable` is implemented only by `com.archimatetool.canvas`).
  Beam keeps both losslessly but does not show them.
- **Decision needed:** show and edit them, or leave them out (they still round-trip).

### 38b · Copy and paste of connections that end on connections · F · P3 · [ ]
- **Why:** part of 38 left open: such connections are skipped when copying today.
- **Acceptance:** copying two figures and the connection-to-connection between them pastes all
  three; Archi's `CopySnapshot` rules (oracle-free, from the source).

### 40b · Distance labels to all neighbours while dragging · F · P3 · [ ]
- **Why:** the open part of 40 (Figma's Alt view); equal-spacing hints are done.

### 94 · In-place name editing on the canvas and in the tree · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:**
  - Archi edits names on the figure: a click on a selected figure's label, a double-click on the
    label, or F2 (`ED/diagram/editparts/ArchimateElementEditPart.performRequest`, `GroupEditPart`,
    `DiagramConnectionEditPart`; F2 = RENAME in `AbstractDiagramEditor.createActions`).
  - Notes edit multi-line (`directedit/MultiLineTextDirectEditManager`).
  - New objects open in editing (`CreateDiagramObjectCommand.editNameOfNewObject`,
    `EDIT_NAME_ON_NEW_OBJECT`, default on).
  - The tree renames in place (`views/tree/actions/RenameAction`).
  - Beam uses `prompt()` (`main.ts` `rename`, `renameConcept`), and new figures keep "Business Actor"
    (`createAt`). Verified.
- **Acceptance:**
  - An edit box over the label opens on: a click on a selected label, a double-click on the label,
    F2 (canvas and tree). Enter or a click outside commits one "Rename" step; Esc cancels.
  - Notes edit multi-line in place (Ctrl+Enter commits). Connection names edit at their label.
  - New elements, groups and notes (palette, drop, Quick Add 110) open in editing, with the default
    name selected.
  - A double-click off the text focuses the inspector.
  - Rewrite the rename tests in `editing.spec.ts`.

### 95 · Relationship and junction attributes in the inspector · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** read/write access and directed association are everyday ArchiMate. Archi edits them in
  `AccessRelationshipSection`, `InfluenceRelationshipSection`, `AssociationRelationshipSection` and
  `JunctionTypeSection` (`ED/propertysections/`). Beam renders them, and the core has `SetAttribute`
  (`edit/command.rs`), but `inspector.ts` has no control, so only scripts can set them. Verified.
- **Acceptance:**
  - Controls:
    - Access type: Write (the default), Read, Access, Read/Write.
    - Influence strength: text.
    - Association: Directed checkbox.
    - Junction: And/Or.
  - A multi-selection of one type changes in one undo step.
  - Oracle: `accessType`, `strength`, `directed="true"` and `type="or"` are written exactly as Archi
    writes them (default omitted), and a jArchi probe reads them back.

### 96 · An Or junction is drawn as an And junction · Bug · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** Archi draws an Or junction as an outline circle in the line colour
  (`ED/diagram/figures/elements/JunctionFigure.paintFigure`, `OR_JUNCTION_TYPE`). `render.ts` `drawNode`
  always fills it, and `RenderNode` carries no junction type. Verified.
- **Acceptance:**
  - An Or junction in the notation fixture (built with jArchi) renders as an outline with
    stroke = line colour, in screenshots and in SVG/PNG export.
  - And junctions are unchanged.

### 97 · Change the type of elements and relationships (Archi's "Set Concept Type") · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** Archi 5 has "Set Concept Type ▸ layer ▸ type" for elements and "Relations ▸ type" for
  relationships (`ED/actions/SetConceptTypeExtensionContributionFactory`,
  `ED/model/commands/SetConceptTypeCommandFactory`). Beam has neither the feature nor a story. Archi's
  rules:
  - It creates a new concept (new id). Name, documentation, properties and features are copied; the
    specialization is not.
  - The folder is kept if it lies in the new type's default folder; otherwise the concept moves to
    that default folder (`getFolderForNewConcept`).
  - Relationship ends are re-pointed. Every figure points to the new concept, with the default figure
    type for it.
  - Relationships that become invalid turn into Associations, after a confirm. Optionally
    "(Changed from X)" is added to their documentation (`ADD_DOCUMENTATION_NOTE_ON_RELATION_CHANGE`).
  - A relationship type is offered only where it stays valid (`isValidTypeForRelationship`).
  - One undo step.
- **Acceptance:**
  - "Change Type ▸" in the canvas and tree menus, for one or several concepts.
  - A Rust test per rule.
  - Oracle: the same change made with jArchi `concept.type = "…"` in real Archi gives the same XML
    tree, apart from the new ids.

### 98 · Drop from the model tree like Archi: connections, several items, relationships, views · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** `ED/diagram/policies/ArchimateDNDEditPolicy.getDropCommand`:
  - Dropped elements get connections to figures already on the view. No connections with Ctrl held
    (`ADD_ELEMENT_CONNECTIONS` in `dnd/ArchimateDiagramTransferDropTargetListener`).
  - A dropped relationship adds its missing ends and its connection (`addRelationshipConcepts`).
  - A dropped view becomes a view reference (`AddDiagramModelReferenceCommand`).
  - Several items are laid out at x += 150, wrapping after 400, y += 100.

  Beam accepts one element and adds no connections: canvas `dragover` takes only
  `ELEMENT_MIME`/`PALETTE_MIME`, and `cmd_add_to_view` runs ARM only for a container. Verified.
- **Acceptance:**
  - Dropping an element next to its neighbours on a view draws the connections. With Ctrl held,
    none.
  - A relationship drop adds both ends and the connection. A view drop creates a
    `DiagramModelReference`.
  - A multi-item drop uses Archi's grid (needs 102).
  - One undo step.
  - Oracle: Archi loads the saved file, and a probe reports the same objects and connections in the
    same order.
  - P3 part: the same drop from Navigator rows (`views/navigator/NavigatorViewerDragHandler`).

### 99 · Reuse an existing relationship when connecting · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** if a relationship of the chosen type already links the two concepts, Archi offers
  "Select" (reuse it) or "New" (`ED/diagram/commands/CreateDiagramArchimateConnectionWithDialogCommand.checkToReuseExistingRelationship`,
  `ChooseRelationDialog`). Beam always dispatches `createConnection` (`showRelationshipMenu`;
  verified). Models fill with duplicates that the Validator then reports.
- **Acceptance:**
  - A dialog lists the existing relationships.
  - "Select" adds only a connection to the chosen relationship (`AddRelationshipToView`). "New"
    creates one.
  - Undo removes only what was added.
  - Oracle: a probe finds one relationship with two diagram connections.
  - Works with Connect, the palette tools (109) and the Magic Connector (90a).

### 100 · Legend: render, create, options · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** Archi 5.10's Legend is a note with the feature `legend`. It lists the concept types and
  specializations used on the view, with their icons.
  - Model: `MD/IDiagramModelNote.isLegend`, `ILegendOptions`.
  - Drawing: `ED/diagram/figures/diagram/LegendGraphics`.
  - Options (`propertysections/LegendSection`): elements, relations, specializations, rows per column
    (15), width offset, sort Name/Category, colours None/Core/User.
  - Defaults: `preferences/LegendPreferencePage`.
  - Palette: `createExtrasGroup`; default size 210×320.

  Beam draws a legend as an empty dog-ear note. "legend" appears nowhere in the core or web. Verified.
- **Acceptance:**
  - P1 part: a legend from a jArchi-built fixture renders like Archi (compare with jArchi
    `renderViewAsBase64` of the view); it updates when the view changes; a palette entry.
  - P2 part, may split: inspector options. Oracle: the `legend` feature string is identical to
    Archi's.

### 101 · Note and group border types · F · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** borderless notes are a common way to title Archi views. Archi offers note borders Dog
  Ear / Rectangle / None (`ED/propertysections/NoteBorderTypeSection`) and group borders Tabbed /
  Rectangle (`GroupBorderTypeSection`). Beam always draws dog-ear notes and tabbed groups (`render.ts`
  `noteFigure`, `groupFigure`).
- **Acceptance:**
  - The five variants render as in Archi (jArchi fixture, screenshots).
  - An inspector choice for a multi-selection.
  - Oracle: `borderType` is written as Archi writes it, and omitted at the default.

### 104 · Line curves and line jumps on connections · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** both are on by default in Archi (`ED/preferences/PreferenceInitializer` l.64–65; `figures/connections/RoundedPolylineConnection`). Beam has neither (`knowledge/archi-internals/rendering.md` l.272), so every view with bendpoints or crossings looks different.
- **Acceptance:** Arcs r ≤ 14 at bendpoints and jumps r = 5 (`rendering.md` l.190–195); Both can be switched off in Settings; Screenshots and image export match Archi's export of a fixture.

### 105 · Connection label position; plain-connection line style and arrowheads · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi places a connection's label at the source, middle or target (`textPosition`), plus an offset (`textRelativePosition`): `ED/propertysections/DiagramConnectionLabelPositionSection`, `…RelativePositionComposite`; Plain connections have dash styles and head/tail arrows as `type` bit flags (`DiagramConnectionLineStyleSection`, `figures/diagram/LineConnectionFigure`); Beam always puts the label in the middle and draws plain connections solid without arrows (`render.ts` `connectionStyle`).
- **Acceptance:** All positions, offsets and `type` combinations render at Archi's locators (jArchi fixture, screenshots); Inspector controls; Oracle on the attributes.

### 106 · A stored line colour on elements overrides the derived colour; edit "derive" · Bug · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** Archi uses `lineColor` only when the feature `deriveElementLineColor` (default true) is false (`ED/diagram/figures/AbstractDiagramModelObjectFigure.getLineColor`). Its Line section has a "Derive from fill colour" toggle (`LineColorComposite`). Beam draws any stored `lineColor` (`render.ts` `n.line_color ?? derivedLine(fill)`) and hides line colour for elements. Verified.
- **Acceptance:** Fixture A (`lineColor` set, feature at its default) renders the derived colour; Fixture B (feature false) renders `lineColor`; Check notes and groups too; Line colour plus a Derive checkbox in the inspector; Oracle on the feature.

### 107 · Icons and images on figures: icon colour, visibility, custom image, image object · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam); (with 14) · **Why:** Archi's sections for this are in `ED/propertysections/`: `IconSection`: image, 9 positions plus Fill; `ImageSourceSection`: from the specialization or custom; `IconVisibleSection` (`iconVisible`) and `IconColorSection` (`iconColor`); `DiagramModelImageSection` and `ImageManagerDialog`. Beam renders image, position and source, but not icon colour or visibility, and edits none of it..
- **Acceptance:** Render `iconColor` and `iconVisible`; An image chooser (model images or upload) for figures and image objects; position and source selects; Oracle on `imagePath`, `imagePosition` and the features. An archive save keeps the images.

### 108 · View references: draw, open and rename like Archi · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi draws a diagram icon on a view reference (`ED/diagram/figures/diagram/DiagramModelReferenceFigure`); A double-click opens the view (`editparts/diagram/DiagramModelReferenceEditPart.performRequest`); The reference's name *is* the view's name (`MD/impl/DiagramModelReference.getName/setName`); Beam draws a plain box and opens the rename prompt. `cmd_rename` (`edit.rs`) writes a `name` onto the reference itself, so the label does not change. Verified.
- **Acceptance:** Drawn like Archi; A double-click opens the view's tab; Rename renames the view. No `name` on the reference (oracle: same XML as Archi after jArchi `view.name = …`); Creation by drop (98).

### 109 · Relationship tools in the palette · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi has one palette tool per relationship type, filtered by the viewpoint (`ED/diagram/ArchimateDiagramEditorPalette.createArchimateRelationsGroup`). Invalid ends show a "no" cursor (`ArchimateDiagramConnectionPolicy.isValidConnection`). Beam's Connect asks for the type after the target: it works, but it is not the Archi habit. Raise to P1 if habit parity is the goal.
- **Acceptance:** A Relations group in Archi's order, with its icons; An armed type creates that relationship; invalid ends are marked while hovering and refused; Falls back to Select per 82; Playwright.

### 110 · Quick Add: new element at the pointer (Shift+A) · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/actions/NewElementHandler` (Shift+A, or Alt-click with `SHOW_QUICK_ADD_ON_TRIGGER`) shows a filterable list of the types the viewpoint allows, plus Junction, Note, Group and Legend.
- **Acceptance:** Shift+A opens the list at the pointer; typing filters; Enter creates the element there, nested with ARM over a container, and starts name editing (94); Esc closes; Playwright.

### 111 · Invert connection direction · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/actions/InvertConnectionAction` and `InvertConnectionCommand` swap source and target, update every diagram connection and reverse its bendpoints. The action is enabled only when the inverse is valid.
- **Acceptance:** A menu entry, disabled when invalid. One undo step; Oracle: XML equal to `InvertConnectionCommand` run headless via jArchi `Java.type`, including the order of the connection lists.

### 112 · Delete from View, keep children · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/actions/DeleteContainerAction` removes a group or element figure and moves its children to its parent, at their absolute positions (`ChangePositionCommand`). It is enabled only for containers with children.
- **Acceptance:** Children stay in place on screen; The removed figure's connections go; the children's stay; One undo step; Archi loads the result (probe).

### 114 · Properties table like Archi's · F · P2 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/propertysections/UserPropertiesSection` offers: common properties of a multi-selection (`getCommonProperties`); New Multiple… (`NewMultiplePropertiesAction`); Sort (`SortPropertiesCommand`); value suggestions per key (`getAllUniquePropertyValuesForKeyForModel`); links that open in the browser. Beam inspects only the first selected object (`main.ts` `inspectSelection`).
- **Acceptance:** With 3 objects selected, the common keys show. An edit or a new property applies to all three in one undo step. Differing values show "(multiple values)"; New Multiple, Sort, value suggestions, and an open-link icon on `http(s)` values; Oracle on the saved properties.

### 123 · Warn when a reconnection changes other views · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/policies/ArchimateDiagramConnectionPolicy` (`SHOW_WARNING_ON_RECONNECT`, on).
- **Acceptance:** A confirm when the relationship is on other views; Cancel changes nothing; A Settings toggle; `reconnect.spec.ts`.

### 124 · Drawing gestures: size on create, Shift constraints, resize several · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** these are GEF behaviours Beam lacks. Beam shows resize handles only for a single selection; `CreationTool`: drag out the size (the core already takes `size`); `DragEditPartsTracker.MODIFIER_CONSTRAINED_MOVE`: Shift moves along one axis; `ResizeTracker.MODIFIER_CONSTRAINED_RESIZE`: Shift keeps the ratio; every selected figure resizes.
- **Acceptance:** each gesture works, snapped as in Archi; tested in `arrange.spec.ts`.

### 125 · A junction can be resized · Bug · P1 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam). Part of the MVP (0.3.0).
- **Why:** Archi's junction is not resizable (`LeafEditPart` → `NonResizableEditPolicy`). Beam draws 8 handles on it (`render.ts`).
- **Acceptance:** no resize handles on a junction, which can still be moved; Playwright.

### 126 · Canvas selection and keys: Select All with connections, marquee modes, Viewpoint ▸, Ctrl+/, Alt+Enter · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi has each of these; Beam's Ctrl+A selects figures only; `ED/diagram/actions/SelectAllAction`: also selects connections; `AbstractPaletteRoot.createMarqueeSelectionStack`: 6 marquee modes; `ArchimateDiagramEditorContextMenuProvider`: a Viewpoint ▸ submenu; `plugin.xml`: M1+/ runs Default Size; Eclipse: Alt+Enter opens Properties.
- **Acceptance:** each one works as in Archi (default marquee unchanged); Playwright.

### 127 · Tooltips on figures · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/figures/AbstractDiagramModelObjectFigure.getToolTip` shows the name and "Type: X" (`VIEW_TOOLTIPS`, on). Beam has tooltips only on connections.
- **Acceptance:** hovering shows name and type (type alone when unnamed); a Settings toggle.

## Done

| # | Story | Proof |
|---|---|---|
| – | Inspector: name, documentation, properties, purpose, relations, views; appearance | `crates/archimate-core/tests/properties_oracle.rs`, `web/e2e/workbench.spec.ts` (e72dc0f) |
| – | Palette with icons (click / drag) | `workbench.spec.ts` |
| – | Context menus on view, figures, connections, bendpoints, tree | `workbench.spec.ts` |
| – | Live connections while dragging; bendpoint editing | `workbench.spec.ts`, `properties_oracle.rs::bendpoints_land_where_they_are_dropped` |
| 11 | Create views, folders, notes, groups; delete views; move items between folders (Archi commands in `knowledge/archi-internals/commands-and-editing.md`) | `structure_oracle.rs` (same model as real Archi), `structure.spec.ts` |
| 12 | Reconnect a connection end, with propagation to other views (`ReconnectDiagramConnectionCommand`) | `reconnect_oracle.rs` (same file as real Archi, list order included), `reconnect.spec.ts`; jArchi `rel.source/target = x` |
| 13 | Copy / paste within and between views (Archi `CopySnapshot`) | `clipboard.rs`, `clipboard.spec.ts` (rules from Archi's source; no headless oracle for pasting) |
| 16 | Zoom, pan, fit; grid and snap (GEF/Draw2d sources, `knowledge/archi-internals/canvas.md`) | `snap.rs` unit tests (GEF SnapToGrid + SnapToGeometry), `canvas.spec.ts`: Archi's zoom levels, Ctrl+=/-/0, Ctrl+wheel around the pointer, fit page/width/height, zoom per view, middle-button and Space panning, grid (Archi's dots + major lines), snap to grid and alignment guides (on by default like Archi, Alt = off) |
| 17 | Layout tools: align, distribute, match size, default size, z-order, arrow-key nudging, multi-select, marquee, eight resize handles, draw.io shortcuts | `layout.rs` (rules from GEF/Archi), `arrange.spec.ts` |
| 38 | Connections that end on other connections: render (Archi's anchors), create and reconnect on the canvas; nested in the file as Archi does | `anchors.rs`, `tests/anchors_oracle.rs` (Archi's computed points for `conn-to-conn.archimate` and `conn-from-conn.archimate`), `conn_to_conn_edit.rs` (identical XML), `conn-to-conn.spec.ts`. Also: Archi's OrthogonalAnchor instead of a chopbox. Open: 38b; label width is estimated (no font metrics in the core) |
| 40 | Smart guides beyond Archi: equal spacing between three figures (row/column gaps, centring between two neighbours) with measured markers, setting in the Grid menu | `snap.rs` tests, `canvas.spec.ts`. Open: 40b |
| 90f | Connection router per view (`ConnectionRouterAction`, `connectionRouterType` 2): "Connection Router ▸ Manual / Manhattan", one undo step; Draw2d's `ManhattanConnectionRouter` ported with its reserved rows and columns and GEF's routing order; bendpoints kept but not used, no bendpoint handles | `crates/archimate-core/tests/manhattan_oracle.rs` (Archi's routed points for 29 connections from an off-screen viewer, `tests/build-fixture-manhattan.ajs`), `web/e2e/router.spec.ts` |
| 90b | Format Painter (`FormatPainterTool`, `FormatPainterInfo`): pick up a snapshot of a figure's or connection's appearance, paste it per click as one undo step "Format Painter", exactly the features Archi copies (fill compared as drawn colours, features with the target's defaults, connection text position and line type, border type only between the same class, no junctions or images); stays active; double-click on the button or empty canvas clears | `crates/archimate-core/tests/format_painter_oracle.rs` (Archi's `createCommand` by reflection on 14 pairs, `tests/build-fixture-format-painter.ajs`: identical XML, undo, redo), `web/e2e/format-painter.spec.ts` |
| 90a | Magic Connector (`MagicConnectionCreationTool`): to empty space or a Group, relationship ▸ layer ▸ element (Ctrl: element first), only valid combinations and viewpoint; "Create Element" = element + figure + relationship + connection in one undo step; between concepts both directions with Archi's phrases; from a relationship too; click-click or drag. Fixed on the way: palette names ("Junction", "Course of Action"), Grouping `textAlignment` | `crates/archimate-core/tests/magic_oracle.rs` (Archi's own commands by reflection, `tests/build-fixture-magic-connector.ajs`: identical XML, menus for 4 sources and 5 pairs), `web/e2e/connect-tool.spec.ts` |
| 82 | Creation tools unload like Archi (`PROPERTY_UNLOAD_WHEN_FINISHED`, decided 2026-12-22): after a connection (also a cancelled or refused one) the Select tool is back and the new connection selected; element tools likewise; Shift+click or double-click on Connect or a palette entry keeps the tool until Esc or another tool (Archi's palette mouse listener in `AbstractDiagramEditor`), marked on the button | `web/e2e/connect-tool.spec.ts` (no oracle: GUI-only tool state) |
| 90e | Appearance in the inspector as Archi's Appearance tab (gradient, fill and line opacity, line width and style, icon colour, font and font colour, image border colour; connections: line width, font), drawn as Archi draws it; Reset Image Aspect Ratio. (Derived line colour, Group/Note border types and Junction attributes: archi-notation lane.) Archi's defaults are not stored, attributes in EMF order (`knowledge/archi-internals/rendering.md` §11) | `appearance_oracle.rs` (Archi's file saves byte for byte; Beam's commands write the same file; `probe-appearance.ajs` reads Beam's file with the same values), `appearance.spec.ts`, `unit/font.test.mjs` |
