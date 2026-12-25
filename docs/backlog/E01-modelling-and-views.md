# E1 · Modelling and editing on views (Archi parity)

**Goal:** everything a modeller does on an ArchiMate view in Archi works in Beam, gives the same file
as Archi, and adds what modern drawing tools offer (draw.io, Figma). The rules come from Archi's
source and are checked against real Archi (oracle).

**Status:** done for everyday modelling. What is left are a few gaps and one open decision (39).

## Open

### 90 · Archi parity: the remaining editor actions · F · P1 · [x] 2026-12-23
- **Why:** compared on 2026-10-16 with Archi's action classes (`editor/diagram/actions`,
  `views/tree/actions`, `diagram/tools`); these exist in Archi and not yet in Beam.
- **Acceptance (one commit each, oracle where the file changes):**
  - ~~**Magic Connector**~~ (90a, done 2026-12-22, see "Done").
  - ~~**Format Painter**~~ (90b, done 2026-12-22, see "Done").
  - ~~**Find / Replace**~~ (90c, done 2026-12-22, see "Done").
  - ~~**Duplicate** elements and views from the tree~~ (90d, done 2026-12-22). **Sort folder: dropped**
    (decided 2026-12-22, following Archi 5.10): `views/tree/actions/SortFolderAction.java` is never
    instantiated, so Archi has no Sort action; its tree is sorted only on screen (`TreeModelViewer`
    comparator), which story 103 brings to Beam.
  - ~~Appearance not in the inspector yet: font (face, size, style), line width, opacity and outline
    opacity, gradient, border colour, reset aspect ratio of images.~~ (done 2026-12-22, 90e)
  - ~~**Connection router** per view~~ (90f, done 2026-12-22, see "Done").
  - ~~**Select same type**; **Paste Special**; **copy view as image to the clipboard**; **Print**; full
    screen~~ (90g, done 2026-12-22, see "Done").
  - ~~**Specializations Manager**~~ (14 in E6, done 2026-12-22).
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

### 126 · Canvas selection and keys: Select All with connections, marquee modes, Viewpoint ▸, Ctrl+/, Alt+Enter · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** Archi has each of these; Beam's Ctrl+A selects figures only; `ED/diagram/actions/SelectAllAction`: also selects connections; `AbstractPaletteRoot.createMarqueeSelectionStack`: 6 marquee modes; `ArchimateDiagramEditorContextMenuProvider`: a Viewpoint ▸ submenu; `plugin.xml`: M1+/ runs Default Size; Eclipse: Alt+Enter opens Properties.
- **Acceptance:** each one works as in Archi (default marquee unchanged); Playwright.

### 127 · Tooltips on figures · F · P3 · [ ]
- From the parity audit of 2026-12-22 (Archi 5.10 against Beam).
- **Why:** `ED/diagram/figures/AbstractDiagramModelObjectFigure.getToolTip` shows the name and "Type: X" (`VIEW_TOOLTIPS`, on). Beam has tooltips only on connections.
- **Acceptance:** hovering shows name and type (type alone when unnamed); a Settings toggle.

### 146 · Bug: a group's text position is stored but always drawn at the top · Bug · P2 · [ ]
- Found while building the MVP (2026-12-23).
- **Why:** found while comparing with Archi's renderings (archi-notation lane).
- **Acceptance:** centre and bottom drawn as Archi does; fixture and screenshot.

### 147 · Bug: long names run out of very small figures · Bug · P3 · [ ]
- Found while building the MVP (2026-12-23).
- **Why:** Archi clips the text to the figure.
- **Acceptance:** text is clipped as in Archi, also in SVG/PNG export.

### 178 · Bug: connections that end at each other in a circle are missing in the saved file · Bug · P2 · [ ]
- **What happens:** a connection can be drawn from or to another connection. Reconnecting one so that it starts at a connection
  that starts at it again (directly or over others) works in Beam. Archi's file nests connections in the one they start at, so
  such a circle has no place in it: the connections are in the open model and on the view, but not in the saved file.
- **Found** by the random tests of 60 (2026-12-24): about 1 in 80 sessions of 150 random commands (`tests/common`, `step`), always
  after `Editor::reconnect`.
- **Probably the same cause:** after some sessions the connections of a figure are in another order in the editor than in its
  file (each right behind the one it starts at). `edit/diff.rs` then compares the fields of two different connections; a debug
  build stops at its assertion, a release build would set the fields of the wrong one. Seen once in about 9,000 sessions, in the
  difference a script run makes: `BEAM_SEEDS=1026-1026 cargo test -p archimate-core --test merge3_random`.
- **Acceptance:** `reconnect` refuses such an end; look at what Archi does (GEF's reconnect request) first. A random test checks
  that every connection of the model is in the file, in the same order.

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
| 98 | Drop from the model tree like Archi: connections, several items, relationships, views | One command `DropOnView`, "Add Elements" (`edit/drop.rs`, after `ArchimateDNDEditPolicy.getDropCommand`): Archi's grid, connections to what the view shows (none with Ctrl; Alt on a Mac), missing ends of relationships, view references, the nesting dialog for several elements. Oracle: the policy itself on 19 views (`tests/build-fixture-tree-drop.ajs`, `tree_drop_oracle.rs`): same figures, places and connections; the order of the connections is random in Archi (hash sets). `tree-drop.spec.ts`. Open (P3): the same drop from the rows of the Analysis tab (Archi: Navigator) |
| 99 | Reuse an existing relationship when connecting | Archi's New Connection dialog (`ChooseRelationDialog`) for the Connect tool / Magic Connector: "Select" adds only a connection (also to and from relationships), "New" creates another. Esc creates nothing (in Archi it means "New"). `web/src/reuse-relationship.ts`, `tree-drop.spec.ts`; Archi probe `tests/probe-tree-drop.ajs`: one relationship, two connections. The palette tools (109) will use the same function |
| 90g | Paste Special (by reference, Ctrl+Shift+V), Select Objects of Same Type, Copy as Image to Clipboard (view and Visualiser, Ctrl+Shift+C), Print (Tiled, Fit Page / Width / Height as Draw2d cuts the pages; paper and orientation; Ctrl+P), Full Screen (F11) | `web/src/view-actions.ts`, `print-view.ts`, command `PasteSpecial`; `clipboard.rs` tests, `view-actions.spec.ts`. Archi's preference "Paste Special: always copy" is not built |
| 90f | Connection router per view (`ConnectionRouterAction`, `connectionRouterType` 2): "Connection Router ▸ Manual / Manhattan", one undo step; Draw2d's `ManhattanConnectionRouter` ported with its reserved rows and columns and GEF's routing order; bendpoints kept but not used, no bendpoint handles | `crates/archimate-core/tests/manhattan_oracle.rs` (Archi's routed points for 29 connections from an off-screen viewer, `tests/build-fixture-manhattan.ajs`), `web/e2e/router.spec.ts` |
| 90b | Format Painter (`FormatPainterTool`, `FormatPainterInfo`): pick up a snapshot of a figure's or connection's appearance, paste it per click as one undo step "Format Painter", exactly the features Archi copies (fill compared as drawn colours, features with the target's defaults, connection text position and line type, border type only between the same class, no junctions or images); stays active; double-click on the button or empty canvas clears | `crates/archimate-core/tests/format_painter_oracle.rs` (Archi's `createCommand` by reflection on 14 pairs, `tests/build-fixture-format-painter.ajs`: identical XML, undo, redo), `web/e2e/format-painter.spec.ts` |
| 90a | Magic Connector (`MagicConnectionCreationTool`): to empty space or a Group, relationship ▸ layer ▸ element (Ctrl: element first), only valid combinations and viewpoint; "Create Element" = element + figure + relationship + connection in one undo step; between concepts both directions with Archi's phrases; from a relationship too; click-click or drag. Fixed on the way: palette names ("Junction", "Course of Action"), Grouping `textAlignment` | `crates/archimate-core/tests/magic_oracle.rs` (Archi's own commands by reflection, `tests/build-fixture-magic-connector.ajs`: identical XML, menus for 4 sources and 5 pairs), `web/e2e/connect-tool.spec.ts` |
| 82 | Creation tools unload like Archi (`PROPERTY_UNLOAD_WHEN_FINISHED`, decided 2026-12-22): after a connection (also a cancelled or refused one) the Select tool is back and the new connection selected; element tools likewise; Shift+click or double-click on Connect or a palette entry keeps the tool until Esc or another tool (Archi's palette mouse listener in `AbstractDiagramEditor`), marked on the button | `web/e2e/connect-tool.spec.ts` (no oracle: GUI-only tool state) |
| 90e | Appearance in the inspector as Archi's Appearance tab (gradient, fill and line opacity, line width and style, icon colour, font and font colour, image border colour; connections: line width, font), drawn as Archi draws it; Reset Image Aspect Ratio. (Derived line colour, Group/Note border types and Junction attributes: archi-notation lane.) Archi's defaults are not stored, attributes in EMF order (`knowledge/archi-internals/rendering.md` §11) | `appearance_oracle.rs` (Archi's file saves byte for byte; Beam's commands write the same file; `probe-appearance.ajs` reads Beam's file with the same values), `appearance.spec.ts`, `unit/font.test.mjs` |
| 94 | In-place name editing on the canvas and in the tree | As GEF direct edit: a click on a selected label (after the double-click time), a double-click on it or F2; notes on several lines (Ctrl+Enter), connections at their label, new figures and tree objects open in editing (setting "Edit the name of a new object", `EDIT_NAME_ON_NEW_OBJECT`); a double-click off the text goes to the Properties. `web/src/inline-edit.ts`, `name-edit.ts`, `inline-edit.spec.ts`; `knowledge/archi-internals/canvas.md` §7e. View references: 108; a new Quick Add object: 110 |
| 97 | Change the type of elements and relationships (Archi's "Set Concept Type") | "Change Type ▸" on the canvas and in the tree, for one or several concepts, one step (`Command::ChangeType`, `edit/change_type.rs`, op `SetConcept`). Invalid relationships become Associations after a question that names them; the rules are checked again when the command runs, and it is refused if other relationships than the agreed ones would change. `change_type_oracle.rs` (jArchi `concept.type`, Archi's `SetConceptTypeCommandFactory`, accepted types of every concept; `build-fixture-change-type.ajs`), `change-type.spec.ts`; `knowledge/archi-internals/commands-and-editing.md` §4.7. jArchi `concept.type = …` in Beam scripts: 136 |
| 95 | Relationship and junction attributes in the inspector: access type, influence strength, directed association, And/Or; a multi-selection of one type is one undo step (core command `setAttributes`) | `notation_extras.rs` (exactly Archi's attributes; `tests/probe-notation-extras.ajs` reads them back), `inspector-attributes.spec.ts` |
| 96 | An Or junction is an outline in the line colour, on the canvas and in exports | `notation_extras.rs`, `notation-extras.spec.ts`; Archi's rendering `tests/fixtures/notation/extras-junctions.png` |
| 100 | Legend (`LegendGraphics`): drawn like Archi with every type's icon, updated with the view, palette entry, all options of Archi's `LegendSection` in the inspector, Default Size fits it to its rows (`knowledge/archi-internals/legend.md`). Not built: the label preferences (`legendLabel_…`) and user default colours (Beam has no such preferences) | `notation_extras.rs` (rows, order and feature string as Archi), `notation-extras.spec.ts`; Archi's renderings `extras-legend.png`, `legend-all.png` (all 72 types) |
| 101 | Note borders Dog Ear / Rectangle / None and group borders Tabbed / Rectangle: drawn and chosen in the inspector, for several figures at once | `notation_extras.rs`, `notation-extras.spec.ts`; Archi's rendering `extras-borders.png` |
| 106 | The line colour is derived from the fill unless the feature `deriveElementLineColor` is false; line colour and "Derive from fill colour" in the inspector for elements, junctions, notes and groups | `notation_extras.rs`, `notation-extras.spec.ts`; Archi's rendering `extras-line-colours.png` |
| 125 | A junction is not resizable (no handles, Match Size skips it) and still moves | `layout.rs`, `notation-extras.spec.ts` |
| 90c | Find/Replace on the model tree (`FindReplaceDialog`, `TreeModelViewerFindReplaceProvider`): Ctrl+H (Ctrl+F stays the tree search), forward/backward from the selection in the tree's order without wrapping, Find All, Replace, Replace All as one "Rename" step, Archi's options. Beyond Archi: documentation and property values, a live match count, a literal replacement (`knowledge/archi-internals/commands-and-editing.md` §4.8) | `find_replace.rs` (the cases of Archi's own tests), `model-commands.spec.ts` |
| 90d | Duplicate (Ctrl+D in the tree) for elements and views (`DuplicateCommandHandler`): one step, copied views open, the copies are selected. Sort folder dropped: Archi 5.10 has none in use | `duplicate_oracle.rs` (Archi's file, ids aside; `tests/build-fixture-duplicate.ajs`), `model-commands.spec.ts` |
| 104 | Line curves and line jumps on connections | 2026-12-23: `web/src/line-path.ts` is a port of Archi's `RoundedPolylineConnection`, on by default, two options in Settings ▸ Canvas, also in exports and print (the Visualiser's lines stay straight). Oracle `build-fixture-line-curves.ajs`: Archi's drawn points for 43 connections, with both options and each alone, all equal (`web/unit/line-path.test.mjs`); `line-curves.spec.ts` |
| 105 | Connection label position; plain-connection line style and arrowheads | 2026-12-23: `anchors.rs` `label_spot` ports Archi's label locators (source, target, middle with eight offsets) and gives the canvas a position that does not depend on the text's size; `render.ts` draws the `type` flags of plain connections. Inspector: label position and offset, line style and both arrows. Oracle `build-fixture-connection-labels.ajs`: 70 labels at Archi's positions, 55 plain connections with every line style and arrowhead (`connection_labels_oracle.rs`, `connection-labels.spec.ts`) |
| 108 | View references: draw, open and rename like Archi | 2026-12-23: Archi's three icons (ArchiMate view, sketch, canvas) in `notation/diagram.ts`; a double-click anywhere opens the view, the inspector shows the view, a rename goes to the view (`cmd_rename`). Sketches and canvases (39) show icon and name, and refuse opening and renaming. Oracle `build-fixture-view-references.ajs`: the same file as Archi after `DiagramModelReference.setName` (`view_references_oracle.rs`, `view-references.spec.ts`) |
| 107 | Icons and images on figures: icon colour, visibility, custom image, image object | 2026-12-23: `notation/image.ts` has the image areas and offsets of Archi's figure classes; groups, notes and view references draw images too, `iconVisible` counts. Inspector: image source, Choose… (`image-chooser.ts`, shared with the Specializations Manager), position, Show icon; command `SetFigureImage` keeps the same bytes once. Oracle `build-fixture-figure-images.ajs`: 148 figures at all ten positions (`web/unit/figure-image.test.mjs`), the settings write Archi's file (`figure_images_oracle.rs`), `figure-images.spec.ts` |
