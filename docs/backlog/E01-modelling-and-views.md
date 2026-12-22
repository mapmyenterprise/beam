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
  - **Format Painter** (`FormatPainterTool`): copy the appearance of one figure onto others.
  - **Find / Replace** in names, documentation and properties (`FindReplaceAction`).
  - **Duplicate** elements and views from the tree (`DuplicateAction`); **Sort folder**.
  - Appearance not in the inspector yet: font (face, size, style), line width, opacity and outline
    opacity, gradient, border colour, reset aspect ratio of images.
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
| 90a | Magic Connector (`MagicConnectionCreationTool`): to empty space or a Group, relationship ▸ layer ▸ element (Ctrl: element first), only valid combinations and viewpoint; "Create Element" = element + figure + relationship + connection in one undo step; between concepts both directions with Archi's phrases; from a relationship too; click-click or drag. Fixed on the way: palette names ("Junction", "Course of Action"), Grouping `textAlignment` | `crates/archimate-core/tests/magic_oracle.rs` (Archi's own commands by reflection, `tests/build-fixture-magic-connector.ajs`: identical XML, menus for 4 sources and 5 pairs), `web/e2e/connect-tool.spec.ts` |
| 82 | Creation tools unload like Archi (`PROPERTY_UNLOAD_WHEN_FINISHED`, decided 2026-12-22): after a connection (also a cancelled or refused one) the Select tool is back and the new connection selected; element tools likewise; Shift+click or double-click on Connect or a palette entry keeps the tool until Esc or another tool (Archi's palette mouse listener in `AbstractDiagramEditor`), marked on the button | `web/e2e/connect-tool.spec.ts` (no oracle: GUI-only tool state) |
