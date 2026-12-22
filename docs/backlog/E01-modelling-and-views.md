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
  - **Magic Connector** (`MagicConnectionCreationTool`): drag from an element to empty space or
    another element, pick a valid relationship and, on empty space, a new element type.
  - **Format Painter** (`FormatPainterTool`): copy the appearance of one figure onto others.
  - **Find / Replace** in names, documentation and properties (`FindReplaceAction`).
  - **Duplicate** elements and views from the tree (`DuplicateAction`); **Sort folder**.
  - ~~Appearance not in the inspector yet: font (face, size, style), line width, opacity and outline
    opacity, gradient, border colour, reset aspect ratio of images.~~ (done 2026-12-22, 90e)
  - **Connection router** per view (Manhattan, `ConnectionRouterAction`); **Select same type**;
    **Paste Special**; **copy view as image to the clipboard**; **Print**; full screen.
  - **Specializations Manager** (`ProfilesManagerDialog`): see 14 in E6.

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

### 82 · Connect tool after a connection is created · F · P3 · [ ]
- **Decided 2026-12-22:** fall back to the Select tool after a connection is created, like Archi
  (`docs/DECISIONS.md`). Beam stays in the Connect tool today (like draw.io;
  `showRelationshipMenu` in `web/src/main.ts`).
- **Archi:** every connection tool entry has `PROPERTY_UNLOAD_WHEN_FINISHED = true`
  (`ArchimateDiagramEditorPalette.createConnectionCreationToolEntry`); Shift+click or a double-click
  on a palette entry makes a creation tool sticky (`AbstractDiagramEditor`, mouse listener on the
  palette viewer).
- **Acceptance:** after a relationship or a plain connection is created, the Select tool is active
  and the new connection selected; Shift+click or double-click on the Connect tool (and the element
  tools, same rule in Archi) keeps it active until Esc or another tool; a Playwright test in
  `web/e2e/`.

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
| 90e | Appearance in the inspector as Archi's Appearance tab (gradient, fill and line opacity, line width and style, derived or own line colour, icon colour, font and font colour, image border colour, Group/Note border type; connections: line width, font), drawn as Archi draws it; Reset Image Aspect Ratio. Archi's defaults are not stored, attributes in EMF order (`knowledge/archi-internals/rendering.md` §11) | `appearance_oracle.rs` (Archi's file saves byte for byte; Beam's commands write the same file; `probe-appearance.ajs` reads Beam's file with the same values), `appearance.spec.ts`, `unit/font.test.mjs` |
