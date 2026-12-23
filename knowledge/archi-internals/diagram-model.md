# Archi diagram model (views, objects, connections, bendpoints)

Reference: Archi `release_5.10.0`. All paths are relative to `sources/`.
Abbreviations: `MODEL = archi/com.archimatetool.model/src/com/archimatetool/model`,
`ED = archi/com.archimatetool.editor/src/com/archimatetool/editor`.
Related files: [metamodel.md](metamodel.md), [file-format.md](file-format.md),
[relationship-rules.md](relationship-rules.md), [commands-and-editing.md](commands-and-editing.md),
[rendering.md](rendering.md), [jarchi-bridge.md](jarchi-bridge.md).

## 1. Class hierarchy (EMF, `archi/com.archimatetool.model/model/archimate.ecore`)

| Class (XML `xsi:type`) | Supertypes / mixins | Own attributes |
|---|---|---|
| `DiagramModel` (abstract) | ArchimateModelObject, **DiagramModelContainer**, Documentable, Properties | `connectionRouterType:int` |
| `ArchimateDiagramModel` | DiagramModel | `viewpoint:String` (default `""`) |
| `SketchModel` | DiagramModel | `background:int` (default 1) |
| `DiagramModelObject` (abstract) | **Connectable**, FontAttribute, LineObject, TextAlignment | `bounds:Bounds` (containment), `fillColor:String`, `alpha:int` (default 255) |
| `DiagramModelArchimateObject` (`DiagramObject`) | DiagramModelObject, DiagramModelContainer, DiagramModelArchimateComponent, TextPosition, Iconic | `archimateElement` (ref), `type:int` (default 0 = figure type) |
| `DiagramModelGroup` (`Group`) | DiagramModelObject, DiagramModelContainer, Documentable, Properties, TextPosition, BorderType, Iconic | – |
| `DiagramModelNote` (`Note`) | DiagramModelObject, TextContent, TextPosition, Properties, BorderType, Iconic | – (legend is a feature) |
| `DiagramModelReference` | DiagramModelObject, TextPosition, Iconic | `referencedModel` → DiagramModel (XML attr `model`) |
| `DiagramModelImage` | DiagramModelObject, BorderObject, DiagramModelImageProvider, Properties, Documentable | (`borderColor`, `imagePath`) |
| `SketchModelSticky` / `SketchModelActor` | DiagramModelObject (+Container for Sticky) | – |
| `DiagramModelConnection` | **Connectable**, FontAttribute, Properties, Documentable, LineObject, TextAlignment | `textPosition`, `source`, `target`, `bendpoints` (containment), `type:int` |
| `DiagramModelArchimateConnection` (`Connection`) | DiagramModelConnection, DiagramModelArchimateComponent | `archimateRelationship` (ref) |
| `DiagramModelBendpoint` | Cloneable | `startX, startY, endX, endY : int` |
| `Bounds` | – | `x, y` (default 0), `width, height` (default **-1**) |

Mixin attributes: `LineObject{lineWidth=1, lineColor}`, `FontAttribute{font, fontColor}`,
`TextAlignment{textAlignment=2}`, `TextPosition{textPosition}`, `BorderType{borderType}`,
`Iconic{imagePosition=2 (TOP_RIGHT)}`, `DiagramModelImageProvider{imagePath}`.
Java interfaces: `MODEL/IDiagramModel*.java`, `IBounds.java`, `IConnectable.java`, `IIconic.java`.

Containment (archimate.ecore): `DiagramModelContainer.children` (XML element `child`) and
`Connectable.sourceConnections` (XML element `sourceConnection`) are **containment**;
`Connectable.targetConnections` is a non-containment back-reference. So a connection is stored
under its *source* object, never under the diagram. See [file-format.md](file-format.md).

Gotcha — impl default differs from ecore: `MODEL/impl/DiagramModelConnection.java` declares
`TEXT_POSITION_EDEFAULT = CONNECTION_TEXT_POSITION_MIDDLE` (1), while
`MODEL/impl/DiagramModelArchimateObject.java` has `TEXT_POSITION_EDEFAULT = 0` (TOP). EMF does
not serialise defaults, so a missing `textPosition` on a connection means **middle**.

## 2. Constants

| Interface | Constant = value |
|---|---|
| `IDiagramModel` | `CONNECTION_ROUTER_BENDPOINT = 0`, `CONNECTION_ROUTER_MANHATTAN = 2` (1 = shortest path, commented out: "doesn't work with connections to connections") |
| `ITextPosition` | `TOP = 0`, `CENTRE = 1`, `BOTTOM = 2` |
| `ITextAlignment` | `LEFT = 1`, `CENTER = 2`, `RIGHT = 4` (bit values matching Draw2d `PositionConstants`) |
| `IDiagramModelConnection` text pos | `SOURCE = 0`, `MIDDLE = 1`, `TARGET = 2`; feature `textRelativePosition` (5.10) uses `CENTER=2, NORTH=1, SOUTH=4, WEST=8, EAST=16` and combinations |
| `IDiagramModelConnection.type` (plain connections only) | bit flags: `ARROW_FILL_TARGET=1, LINE_DASHED=2, LINE_DOTTED=4, ARROW_FILL_SOURCE=8, ARROW_HOLLOW_TARGET=16, ARROW_HOLLOW_SOURCE=32, ARROW_LINE_TARGET=64, ARROW_LINE_SOURCE=128` |
| `IDiagramModelObject` features | `lineAlpha` (255), `gradient` (`GRADIENT_NONE=-1`, 0..3 = TOP/LEFT/RIGHT/BOTTOM), `iconVisible` (0 if-no-image, 1 always, 2 never), `iconColor` (""), `deriveElementLineColor` (true), `lineStyle` (-1 default, 0 solid, 1 dashed, 2 dotted, 3 none) |
| `IDiagramModelArchimateObject` features | `hideJunctionArrows` (false), `imageSource` (0 profile, 1 custom) |
| `IDiagramModelGroup` | `BORDER_TABBED = 0` (default), `BORDER_RECTANGLE = 1` |
| `IDiagramModelNote` | `BORDER_DOGEAR = 0`, `BORDER_RECTANGLE = 1`, `BORDER_NONE = 2`; legend = feature `legend` |
| `IIconic` | `imagePosition` 0..8 = TOP_LEFT … BOTTOM_RIGHT (row-major 3x3), `9 = FILL`; default 2; semantics and placement in §12 |

"Features" are stored as generic name/value pairs (`getFeatures().getBoolean(...)`, see
`MODEL/impl/DiagramModelObject.java#getDeriveElementLineColor`), not as EMF attributes.

## 3. Nesting and bounds semantics

- **Nesting = containment.** `IDiagramModel`, `IDiagramModelArchimateObject`, `IDiagramModelGroup`
  and `SketchModelSticky` implement `IDiagramModelContainer.getChildren()`. Notes, references,
  images and junction figures don't have children.
- **Coordinates are relative to the parent's top-left.** Every container figure has a
  `FreeformLayer` with an `XYLayout` as content pane, sized to the whole figure
  (`ED/diagram/figures/AbstractContainerFigure.java#getMainFigure`,
  `AbstractTextControlContainerFigure#setUI` mainLocator). There's no inset or title offset.
  `ED/model/DiagramModelUtils.java#getAbsoluteBounds(IDiagramModelObject)` simply adds the
  `x/y` of every ancestor `IDiagramModelObject`. `getRelativeBounds` reverses that.
- **Bounds → figure:** `ED/diagram/editparts/AbstractBaseEditPart.java#refreshBounds` passes
  `Rectangle(x, y, width, height)` unchanged as the XYLayout constraint. Draw2d's `XYLayout` replaces
  a `-1` width/height with the child's `getPreferredSize()` (Draw2d behaviour; the library isn't in
  `sources/`). The child's preferred size is
  `AbstractDiagramModelObjectFigure#getPreferredSize → getDefaultSize()`:
  1. if `IIconic` with `imagePosition == FILL`, it has an image and (if it's a container) no
     children → the image's pixel size;
  2. else `uiProvider.getDefaultSize()` (fallback `IGraphicalObjectUIProvider.defaultSize()` = 120×55).
  3. Containers (`AbstractContainerFigure#getDefaultSize`): if there are children →
     `max(child.x+child.w+10, child.y+child.h+10)` unioned with (2).
- New objects normally get explicit sizes: `ED/diagram/ArchimateDiagramModelFactory.java#createDiagramModelArchimateObject`
  calls `dmo.setBounds(0, 0, size.width, size.height)` with `provider.getDefaultSize()`. Files from
  older versions or scripts may still contain `-1`.
- **Pitfall:** `DiagramModelUtils.getAbsoluteBounds` / `getAbsoluteBendpointPositions` use the raw
  `-1` values. A Rust core must resolve the default size *first*.

Default sizes (`ED/ui/factory/**/…UIProvider#getDefaultSize`):

| Object | Size | Source |
|---|---|---|
| ArchiMate element (default) | pref `DEFAULT_ARCHIMATE_FIGURE_WIDTH/HEIGHT` = **120 × 55** | `ED/preferences/PreferenceInitializer.java`, `elements/AbstractArchimateElementUIProvider#getDefaultUserPreferenceSize` |
| Function, Principle — figure type 1 | square `min(w,h)` → 55 × 55 | `AbstractFunctionUIProvider`, `PrincipleUIProvider#getDefaultSizeForFigureType` |
| Junction | 15 × 15 | `elements/JunctionUIProvider` |
| Grouping (element) / Group | 400 × 140 | `elements/GroupingUIProvider`, `diagram/GroupUIProvider` |
| Note / Legend note | 185 × 80 / 210 × 320 | `diagram/NoteUIProvider` |
| Diagram reference | 120 × 55 | `diagram/DiagramModelReferenceUIProvider` |
| Image | 200 × 150 | `diagram/DiagramImageUIProvider` |
| Sketch actor / sticky | 75 × 100 / 135 × 70 | `sketch/SketchActorUIProvider`, `SketchStickyUIProvider` |

## 4. Diagram object kinds

- **`IDiagramModelArchimateObject`** references one `IArchimateElement`. `type` selects the
  alternate figure (0 / 1, see [rendering.md](rendering.md)). The initial value comes from the
  preference `"defaultFigure" + eClass.getName()` (`ArchimateDiagramModelFactory`, key
  `IPreferenceConstants.DEFAULT_FIGURE_PREFIX`). There's no `setDefault`, so it's 0 unless the user changed it.
  The factory also sets `textPosition`/`textAlignment` from the provider, default colours
  (`ColorFactory.setDefaultColors`) and `gradient` from the preferences.
- **`IDiagramModelGroup`**: a visual container with no model concept. It can contain any objects.
  Text is aligned LEFT by default (`GroupUIProvider#getDefaultTextAlignment`).
- **`IDiagramModelNote`**: free text in `content` (`ITextContent`). It can be a *legend*
  (`isLegend()`, `LEGEND_MODEL_NAME = "DiagramModelLegend"`) and is aligned LEFT by default.
- **`IDiagramModelReference`**: points to another `IDiagramModel` (`referencedModel`). It's drawn
  as a rectangle plus a diagram icon (`ED/diagram/figures/diagram/DiagramModelReferenceFigure.java`).
- **`IDiagramModelImage`**: an image from the archive (`imagePath`) plus `borderColor`.
- Both Note and Group connect to anything, including through plain `IDiagramModelConnection`s.

## 5. Connections

| | `IDiagramModelConnection` | `IDiagramModelArchimateConnection` |
|---|---|---|
| Meaning | Plain visual line (notes, groups, sketch) | Visual of an `IArchimateRelationship` |
| Style | `type` bit flags (arrows / dash) → `LineConnectionFigure` | Fixed by relationship class (see rendering.md) |
| Ends | any `IConnectable` | must mirror the relationship's source/target concepts |

- **Connection-to-connection:** `IDiagramModelConnection extends IConnectable`, so a connection can
  be the source or target of another connection (e.g. association to a relationship).
  `ED/diagram/editparts/ArchimateRelationshipEditPart.java` returns a `LineConnectionAnchor` for
  both ends. `LineConnectionAnchor#getLocation` = `getOwner().getPoints().getMidpoint()`, i.e. the
  midpoint *of the point list*. Draw2d `PointList.getMidpoint`: middle point if the count is odd,
  else the average of the two middle points. Its **reference point** is the inherited Draw2d
  `AbstractConnectionAnchor#getReferencePoint` = centre of the connection figure's bounds.
  Which relationships may attach to a relationship is covered in [relationship-rules.md](relationship-rules.md).
  Measured: §5.1 (connection as target), §5.1a (connection as source, nested `<sourceConnection>` in the file).
- **Anchors on objects** (`ED/diagram/editparts/AbstractConnectedEditPart.java#getSourceConnectionAnchor`):
  if pref `USE_ORTHOGONAL_ANCHOR` (default **true**) → `OrthogonalAnchor` (extends `ChopboxAnchor`;
  it tries to produce horizontal/vertical end segments). Otherwise the figure's
  `getDefaultConnectionAnchor()`: `ChopboxAnchor` (default), `EllipseAnchor` (Junction),
  `RoundedRectangleAnchor` (Service, Process type 0). The reference point is the Chopbox centre
  `x + w/2, y + h/2` (int division) in absolute coordinates. `OrthogonalAnchor` doesn't override it.
- **Routers** (`ED/diagram/editparts/AbstractDiagramPart.java#setConnectionRouter`):
  `MANHATTAN (2)` → Draw2d `ManhattanConnectionRouter` (bendpoints are ignored and can't be edited:
  `DiagramConnectionEditPart#refreshBendpoints` returns early, `refreshBendpointEditPolicy`
  removes the policy). Otherwise `FanRouter` → `BendpointConnectionRouter`. `FanRouter` (Draw2d)
  spreads out overlapping connections that share the same end points.
- **Self-connections** get 3 bendpoints automatically:
  `ED/diagram/commands/CreateDiagramConnectionCommand.java#createBendPointsForCircularConnectionCommand`.
  It uses `w = max(100, 0.6·width)`, `h = max(60, 0.6·height)` and relative dims
  `(w,0)`, `(w,h)`, `(0,h)`, each identical for start and end.

### 5.1 Connection-to-connection, oracle-verified (Archi 5.10.0, jArchi 1.12.0)

Fixture `tests/fixtures/conn-to-conn.archimate` + render `tests/fixtures/expected/conn-to-conn-main-view.png`, built by
`tests/build-fixture-conn-to-conn.ajs`. Geometry read from Archi's own figures in an off-screen viewer with draw2d
autoscale off, i.e. Archi at 100 % (model coordinates). All figures 120×55, line jumps and curves on (defaults).

**File format.** The connection that something attaches to carries `targetConnections="<id of the attached
connection>"` on its own `<sourceConnection>` element, between `id` and `source` (EMF feature order, same as on a
`DiagramObject`). The attached connection lives under its source figure as usual, with `target="<connection id>"`.
The model relationship is a normal `<element xsi:type="archimate:AssociationRelationship" … target="<relationship id>">`.
jArchi: `view.add(rel, sourceDO, targetConnectionProxy)` accepts a connection proxy as an end.

**Measured (model coordinates):**

| Case | Connection | Points (Archi) | Figure bounds | Ref (bounds centre) |
|---|---|---|---|---|
| A | Assignment Actor→Role, straight | (160,67) (400,67) | (150,53 262×29) | (281,67) |
| A | Association App→assignment | (260,220) **(280,67)** | (250,57 41×174) | |
| B | Access Process→Object, 1 bendpoint `-180,-87 / 180,-87` | (403,403) (280,340) (160,400) | (149,330 265×84) | (281,372) |
| B | Association Server→access | (600,305) **(280,340)** | (270,295 341×56) | |
| C | Triggering Event→Step "on time", straight | (160,627) (400,627) | (150,609 262×37), label (259,619 42×17) | (281,627) |
| C | Association Rule→triggering, 1 bendpoint `80,-87 / 79,73` | (340,760) (360,700) **(280,627)** | (270,617 101×154) | |

Rules this confirms:
1. **The end on a connection is `PointList.getMidpoint()`** of the other connection's points, whatever the
   reference: (280,67) and (280,627) for 2 points (integer average of the two middle points), the bendpoint itself
   (280,340) for 3 points. It is not the bounds centre (281,…), so the line does not end where the anchor's
   reference point is.
2. **The reference point is the bounds centre** `x + w/2, y + h/2` (int division) of the other connection's figure.
   The bounds are the union of the point-list bounds (inclusive, so max+1), the visible decorations
   (`BallEndpoint`, `PolygonDecoration`, `PolylineDecoration`) and the label `FlowPage` if it has text (an empty label is
   a 0-width box and does not count), expanded by 10 on each side when line jumps are on. The label moves the
   reference only if it sticks out asymmetrically (here it doesn't: "on time" is centred on the midpoint).
   Rule's bendpoint was created GUI-style against ref (281,627): `endX = 360 - 281 = 79`, not 80.
3. **Source end on the figure (`OrthogonalAnchor`)**, reference = the other end's reference point or the first
   bendpoint. If the reference lies in the central 5×5 of the *remote figure's* bounds (always true for a straight
   connection, because the reference *is* that centre), the reference is replaced by the middle of the overlap
   `((max(l1,l2) + min(r1,r2)) / 2, (max(t1,t2) + min(b1,b2)) / 2)`; for a connection end the remote figure is the
   other **connection figure**, with its +10 expanded bounds. App: x = (max(150,200) + min(412,320)) / 2 = 260, so
   the line leaves App's top at (260,220), not at x 281. Then the reference is classified LEFT/LEFT_CORNER/MIDDLE/
   RIGHT_CORNER/RIGHT × TOP/…/BOTTOM against the box (corner zones = arc size, 0 for rectangles): MIDDLE|TOP gives
   `(ref.x, top)`, a pure LEFT|BOTTOM etc. gives the box corner (Server (600,305); Rule (340,760) towards the bendpoint),
   rounded figures use the arc formulas (Process start (403,403), consistent with a 20 px arc: 400 + 10 - (int)(cos45°·10)). Full algorithm and 92 measured cases: §5.2.
4. Painting: the attached line is drawn over the other connection's label (Rule's line ends in the "i" of "on time");
   later connections paint over earlier ones, labels included. Bendpoints are drawn with line curves (radius ≤ 14).
5. HiDPI trap: with draw2d autoscale on (default on Windows), Archi computes anchors in display-zoom space and rounds
   them back, e.g. (280,66) instead of (280,67) at 150 %. Beam must match the 100 % numbers above
   (error-log 2026-10-14 "Connection-to-connection oracle").

### 5.1a Connection *from* a connection, oracle-verified (Archi 5.10.0, jArchi 1.12.0)

Fixture `tests/fixtures/conn-from-conn.archimate` + `tests/fixtures/expected/conn-from-conn.txt` (geometry lines in the
`anchors-geometry.txt` format, then `OUT|rule|plain|gui` lines) + render `tests/fixtures/expected/conn-from-conn.png`,
built by `tests/build-fixture-conn-from-conn.ajs`. Same viewer setup as §5.1 (100 %, all figures 120×55).

**File format.** `sourceConnections` is a containment list of every `IConnectable`, so a connection whose source is a
connection is a `<sourceConnection>` element **nested inside its source connection's `<sourceConnection>`**, to any
depth (a chain C1 → C2 → C3 is three levels of nesting under C1's source figure). Inside a connection, the nested
`<sourceConnection>` children come **before** its `<bendpoint>` children (EMF feature order: `IConnectable`'s
`sourceConnections` precede `IDiagramModelConnection`'s `bendpoints`), and several nested ones keep connect order
(here the association C2, then the plain connection to Note C). Attributes stay `[xsi:type] id [targetConnections]
source target [archimateRelationship]`; `source` is the id of the enclosing connection. The source connection does
*not* list it (only incoming connections go into `targetConnections`). A plain connection keeps having no `xsi:type`.
```xml
<sourceConnection xsi:type="archimate:Connection" id="C1" source="Server-DO" target="Portal-DO" archimateRelationship="serving">
  <sourceConnection xsi:type="archimate:Connection" id="C2" source="C1" target="Goal-DO" archimateRelationship="assoc2">
    <sourceConnection xsi:type="archimate:Connection" id="C3" source="C2" target="Owner-DO" archimateRelationship="assoc3"/>
    <bendpoint startX="-121" startY="93" endX="-120" endY="-107"/>
  </sourceConnection>
  <sourceConnection id="P" source="C1" target="NoteC-DO"/>
</sourceConnection>
```
The relationship itself is a normal `<element xsi:type="archimate:AssociationRelationship" … source="<relationship id>" …>`.
jArchi: `view.add(rel, sourceConnectionProxy, targetDO)` and `view.createConnection(relConnProxy, note)` work.

**Measured (model coordinates):**

| Connection | Points (Archi) | Figure bounds | srcRef | tgtRef |
|---|---|---|---|---|
| Access App→Data, straight | (160,67) (400,67) | (150,53 262×29) | | |
| Association access→Req | **(280,67)** (280,220) | (270,57 21×174) | (281,67) | (280,247) |
| Plain Note A→access | (620,160) **(280,67)** | (270,57 361×114) | (680,187) | (281,67) |
| C1 Serving Server→Portal, straight | (160,427) (400,427) | (150,413 262×29) | | |
| C2 Association C1→Goal, bendpoint `-121,93 / -120,-107` at (160,520) | **(280,427)** (160,520) (220,600) | (150,417 141×194) | (281,427) | (280,627) |
| C3 Association C2→Owner, straight | **(160,520)** (155,720) | (145,510 26×221) | (220,514) | (100,747) |
| Plain C1→Note C | **(280,427)** (620,560) | (270,417 361×154) | (281,427) | (680,587) |

Rules this confirms (all as §5.1, mirrored to the source end):
1. A source end on a connection is `LineConnectionAnchor` = `PointList.getMidpoint()` of the source connection; for C3
   that is C2's bendpoint (3 points), even though C2 itself starts on a connection. Its reference point is the bounds
   centre of the source connection's figure (C3 srcRef (220,514) = centre of C2's (150,417 141×194)).
2. The figure end uses `OrthogonalAnchor` with the source anchor's **reference point**, not its location. A straight
   connection from a connection therefore takes the overlap rule (§5.1 rule 3) with the source connection's figure
   bounds as the remote box: Req x = (max(220,150) + min(340,412)) / 2 = 280; Owner x = (max(40,150) + min(160,291)) / 2
   = 155, so C3 ends at (155,720) while it starts at (160,520). The bendpoint of C2 was created GUI-style against
   srcRef (281,427), hence `startX = 160 - 281 = -121`.
3. Routing order: C3 needs C2's points, which need C1's; Archi resolves it through figure validation. Beam must route
   connections in dependency order (source *and* target ends).

**What may be created (all verified, `conn-from-conn.txt` b–d):**
- `createRelationship` with a relationship as source: only **association**, to any of the 60 non-junction element
  types; refused to a Junction, to a relationship (relationship → relationship), and to the relationship's own source
  or target element (`hasDirectRelationship`). Details: [relationship-rules.md](relationship-rules.md) §3.
- GUI policy (`ArchimateDiagramConnectionPolicy`): ArchiMate connection→connection is refused for every type;
  connection→figure and figure→connection only association. Plain connection: note↔relationship connection ok;
  relationship connection ↔ relationship connection or element refused (no Note/Group/Reference end).
- jArchi `createConnection` (plain): note↔relationship connection ok; refused for two ArchiMate ends ("Cannot create
  plain connection between two ArchiMate concepts") and for a plain connection at either end ("Cannot create plain
  connection to another plain connection"). The GUI agrees in effect: the policy statics say plain-connection → note is
  ok, but `DiagramConnectionEditPart` (plain line) is not a `NodeEditPart` and has no `GRAPHICAL_NODE_ROLE` policy, so
  only `ArchimateRelationshipEditPart` can be an end in the editor.
- **Loading is not checked.** An association relationship → relationship built on the EMF objects and drawn between two
  connections (`tests/models/conn-from-conn-forced.archimate`, sandbox) saves, reloads and draws midpoint to midpoint:
  (280,67) (280,327) between two straight connections at y 67 and 327. Beam should draw such foreign files the same way.

### 5.2 Connection ends on figures: OrthogonalAnchor, oracle-verified (Archi 5.10.0, jArchi 1.12.0)

Fixture `tests/fixtures/anchors.archimate` + `tests/fixtures/expected/anchors-geometry.txt` (one line per connection:
`conn=…|source=…|target=…|points=x,y …|bounds=x,y,w,h|case=…`, model coordinates, LF) + render
`tests/fixtures/expected/anchors-main-view.png`, built by `tests/build-fixture-anchors.ajs`: 92 connections in 92 cases
(rectangles in all relative positions, the six arc-20 types, service type 1, value type 1, process/function type 1,
Junction, Group, Note, Grouping, 1 and 2 bendpoints, nesting up to two levels, FanRouter). The script also ports the
anchors below to plain JS and compares all 184 end points with Archi's: **184/184 match**.

**Which anchor.** `ED/diagram/editparts/AbstractConnectedEditPart#getSource/TargetConnectionAnchor`: with the
preference `orthogonalAnchor` (`USE_ORTHOGONAL_ANCHOR`, default **true**) every figure gets an `OrthogonalAnchor`,
whatever its shape: elements, Group, Note, Grouping, nested figures. Only `LeafEditPart` (= **Junction**,
`ui/factory/elements/JunctionUIProvider`) returns `canUseOrthogonalAnchor() = false` and uses
`JunctionFigure#getDefaultConnectionAnchor` = draw2d **`EllipseAnchor`**. The figures' own default anchors
(`RoundedRectangleAnchor`, `GroupFigureConnectionAnchor` with its tab shift, Value's `EllipseAnchor`, …) only apply when
the preference is off.

**Reference point** of any anchor = centre of the owner's bounds, `x + w/2, y + h/2` (int division), absolute.
The router (`FanRouter` → `BendpointConnectionRouter`, `ED/diagram/editparts/AbstractDiagramPart#setConnectionRouter`)
asks the source anchor for `getLocation(ref)` with ref = first bendpoint or else the target anchor's reference point,
and the target anchor with the last bendpoint or else the source anchor's reference point.

**`OrthogonalAnchor.getLocation(ref)`** (`ED/diagram/editparts/OrthogonalAnchor.java`), box = owner bounds (absolute):
1. *Overlap rule.* Remote = the figure at the other end. If ref lies in the remote box's central rectangle
   (remote shrunk by `(w-5)/2`, `(h-5)/2`, `contains` = half-open), ref becomes the middle of the overlap of the two
   boxes: `((max(l1,l2) + min(r1,r2)) / 2, (max(t1,t2) + min(b1,b2)) / 2)` (int). For a straight connection this
   always fires (ref *is* the remote centre); for a bendpoint it practically never does. Without overlap on an axis
   this is the middle of the gap, which is what puts diagonal ends on corners.
2. *Classify* ref against the box with the corner dimension `c` (see below), `c.w/2`, `c.h/2` int:
   x: `< l` LEFT, `< l + c.w/2` LEFT_CORNER, `< r - c.w/2` MIDDLE, `< r` RIGHT_CORNER, else RIGHT; y likewise
   (TOP, TOP_CORNER, CENTER, BOTTOM_CORNER, BOTTOM). Right/bottom edges are exclusive: ref.x = r counts as RIGHT.
3. *Result.* MIDDLE|TOP → `(ref.x, t)`, LEFT|CENTER → `(l, ref.y)` etc. (straight line out of the edge).
   LEFT|TOP etc. → the 45° point of the corner arc: `l + c.w/2 - (int)(cos45·c.w/2.0)`,
   `t + c.h/2 - (int)(cos45·c.h/2.0)` (for rectangles the box corner). LEFT_CORNER|TOP etc. → `(ref.x, arc y)` with
   `y = t + c.h/2 - (int)(sin(acos((l + c.w/2.0 - ref.x)/(c.w/2.0)))·c.h/2.0)`; LEFT|TOP_CORNER etc. →
   `(arc x, ref.y)` with cos/asin. Note the mix of int `c/2` and double `c/2.0`. Any other combination (ref inside the
   box, also *_CORNER|*_CORNER) → the box centre.

**Corner dimension** (`OrthogonalAnchor#getCornerDimension`, measured via reflection):

| Figure | Corner | Measured |
|---|---|---|
| figure delegate is `RoundedRectangleFigureDelegate`: Process, Event, Function, Service, Capability, Work Package type 0 (also Interaction, Course of Action, Value Stream type 0) | 20 × 20 | P/E/F/S/C/W 01–04 |
| Service type 1 (`ServiceFigureDelegate#getArc`) | `(min(h, w*8/10), h)` | 120×55 → 55×55, 200×55 → 55×55, 60×100 → 48×100 |
| Value type 1 (`ValueFigure`) | the figure size (ellipse) | 120×55 → 120×55 |
| everything else: Actor, Node, Process type 1 (arrow), Function type 1 (chevron), Value type 0, Group, Note, Grouping | 0 × 0 (rectangle) | |

With the ellipse corner the MIDDLE/CENTER bands are empty (`l + w/2 … r - w/2`), so every outside reference uses an
arc formula; e.g. V01 ends at (142,2647) and (311,2647), V03 at (997,2636) (on the ellipse, 19 px above its bottom).

**Measured examples** (case: points):

| Case | Boxes | Points | Rule |
|---|---|---|---|
| R01 same row | (40,40 120×55) → (290,40 120×55) | (160,67) (290,67) | overlap y 40..95 → 67 |
| R02 offset rows | → (710,70) | (580,82) (710,82) | overlap y 70..95 → 82 |
| R07 diagonal | (40,360) → (290,510) | (160,415) (290,510) | gap middle → box corners |
| R15 odd sizes | (880,680 121×57) → (1130,700 95×41) | (1001,718) (1130,718) | (700+737)/2 = 718 |
| R14 touching | (460,680) → (580,680), no gap | **(580,707) (640,707)** | target: ref.x 580 is MIDDLE of its own box → centre |
| R17 overlapping | (1720,680) → (1780,710) | **(1780,707) (1840,737)** | both refs inside → centre to centre |
| P01 arc 20, overlap in corner zone | (40,1000) → (290,1040) | (159,1047) (291,1047) | RIGHT\|BOTTOM_CORNER / LEFT\|TOP_CORNER |
| P02 arc 20, diagonal | (460,1000) → (710,1150) | (577,1052) (713,1153) | 45° points: 580−10+7, 1055−10+7 |
| P03 arc 20, vertical corner zone | (880,1000) → (995,1150) | (997,1052) (997,1155) | RIGHT_CORNER\|BOTTOM, LEFT_CORNER\|TOP |
| SV06 service 60×100 | (2140,2280) → (2290,2360) | (2190,2370) (2300,2370) | arc 48×100 |
| B04 rounded, 1 bendpoint (1415,4320) | (1300,4200) → (1550,4350) | (1415,4253) (1415,4320) (1553,4353) | ref = bendpoint, no overlap rule |
| B05 rounded, 2 bendpoints | (1720,4200) → (1970,4200) | (1722,4205) (1695,4205) (2110,4250) (2088,4250) | LEFT\|TOP_CORNER, RIGHT\|BOTTOM_CORNER |
| X03 two levels nested | absolute (920,4910) → (980,5080) | (1010,4965) (1010,5080) | boxes are absolute (sum of parents) |

**Shapes are ignored beyond the corner.** Group (tab), Note (dog-ear), Process type 1 (arrow), Function type 1
(chevron) are anchored on their bounding box: G04's line ends in the empty space right of the group's tab
(1080,3607), N02's on the cut-off dog-ear corner (1905,3640), PT02's beyond the arrow tip. Archi draws it like that.

**Junction (`EllipseAnchor`, draw2d):** `r = bounds` translated by (−1,−1) and grown by 1 (15×15 at (x,y) → 16×16 at
(x−1,y−1)), c = `r.getCenter()`, d = ref − c. d.x = 0 → `(ref.x, d.y > 0 ? r.bottom : r.y)`; d.y = 0 →
`(d.x > 0 ? r.right : r.x, ref.y)`; else with floats `k = (float)(d.y·r.w)/(d.x·r.h)`, `k = k·k`,
`(c.x + (int)(r.w·±0.5f / sqrt(1+k)), c.y + (int)(r.h·±0.5f / sqrt(1+1/k)))`. No overlap rule on the junction side,
and its reference is the other figure's **centre**, so a line between an element and a junction is generally *not*
orthogonal: J05 actor (1720,3240 120×55) → junction (1820,3390): (1827,3295) (1825,3390), slanted, because the actor
end uses the overlap middle 1827 and the junction end aims at the actor centre. J01 ends 1 px left of the junction
(289,3267) because of the −1 shift; J04 vertical ends at (1359,3254), not on r.bottom 3255 (int truncation).

**FanRouter (not in the model).** `AutomaticRouter`/`FanRouter` (separation 10) runs before the bendpoint router.
Connections *without* bendpoints whose two anchors are equal (same owners, either direction: `ChopboxAnchor.equals`
compares owner and box) collide; the n-th one (1-based, in routing = creation order) gets one extra middle point:
`mid = ((s+e)/2)` int; `ray = e − s` if `e.getPosition(s)` (position of s seen from e) is SOUTH or EAST, else `s − e`;
`sep = 10·ray/|ray|`; n even: `mid + (n/2)·(−sep.y, sep.x)`, n odd: `mid + (n/2)·(sep.y, −sep.x)`, cast with `(int)`;
not inserted when it equals mid (so n = 1 stays straight). Measured: FAN01 2nd (160,5187) **(225,5177)** (290,5187);
FAN02 2nd (530,5287), 3rd (510,5287); FAN03 reverse direction still collides: (1130,5310) **(1070,5253)** (1000,5215).
The end points are computed before the insert (references = centres). Beam must reproduce this at render time.

**Connection figure bounds** in the txt are the polyline bounds (inclusive, max+1) expanded by 10 on each side
(line jumps) unioned with decorations; e.g. R01 (160,67)-(290,67) → (150,57 151×21).

## 6. Bendpoint representation and math

`IDiagramModelBendpoint` stores two offsets: `(startX,startY)` relative to the **source anchor
reference point** and `(endX,endY)` relative to the **target anchor reference point**.

Creation / move (`ED/diagram/policies/ManualBendpointEditPolicy.java#getCreateBendpointCommand`,
`#getMoveBendpointCommand`):
```java
Point ref1 = getConnection().getSourceAnchor().getReferencePoint();
Point ref2 = getConnection().getTargetAnchor().getReferencePoint();
command.setRelativeDimensions(p.getDifference(ref1), p.getDifference(ref2)); // p - ref
```
`CreateBendpointCommand#execute` copies `dim1 → startX/startY` and `dim2 → endX/endY` and inserts the
bendpoint at `index`.

Rendering (`ED/diagram/editparts/DiagramConnectionEditPart.java#refreshBendpoints`):
```java
RelativeBendpoint rbp = new RelativeBendpoint(getConnectionFigure());
rbp.setRelativeDimensions(new Dimension(bp.getStartX(), bp.getStartY()),
                          new Dimension(bp.getEndX(),   bp.getEndY()));
rbp.setWeight((i + 1) / ((float)bendpoints.size() + 1));
```
Draw2d `RelativeBendpoint#getLocation` (and Archi's own headless copy
`ED/model/DiagramModelUtils.java#getAbsoluteBendpointPositions`) computes, for the i-th of n bendpoints (0-based):

```
w   = (i + 1) / (n + 1)
a1  = source reference point  (centre of source abs. bounds, int division)
a2  = target reference point
P.x = (a1.x + startX) * (1 - w) + (a2.x + endX) * w
P.y = (a1.y + startY) * (1 - w) + (a2.y + endY) * w        // DiagramModelUtils truncates with (int)
```
Consequences:
- If neither end has moved since creation, both terms equal P, so the weight has no effect.
- If the source moves by Δ, bendpoint i moves by `Δ·(1-w)`. Bendpoints near the source follow it more
  ("rubber-banding").
- The inverse (`DiagramModelUtils#createBendPointFromAbsolutePosition`) is `start = P - a1`, `end = P - a2`.
- `DiagramModelUtils` only supports object-to-object (it says "TODO: connections not yet supported").
  For connection ends, use the `LineConnectionAnchor` reference point: the centre of the other
  connection's **figure** bounds (point list + visible decorations + non-empty label, then +10 on each
  side when line jumps are on, which leaves the centre unchanged). Oracle-verified, see §5.1.
- Final polyline = `[sourceAnchor.getLocation(firstBendpoint or targetRef), bendpoints…, targetAnchor.getLocation(lastBendpoint or sourceRef)]`
  (Draw2d `BendpointConnectionRouter`).
- When a connection is inverted, start and end are swapped and the list is reversed
  (`ED/diagram/commands/InvertConnectionCommand.java`).

## 7. Z-order

- The order of a container's `children` list is the paint order: later children paint on top. The
  edit part children follow model order. `ED/diagram/actions/ObjectPositionAction.java` (bring to front / forward / backward / send to back) reorders `children` with `EList.move`
  (see [commands-and-editing.md](commands-and-editing.md)).
- A child is always painted above its parent (it's inside the parent figure's content pane).
- Connections live on GEF's `CONNECTION_LAYER` (`AbstractDiagramPart#setConnectionRouter` uses
  `getLayer(LayerConstants.CONNECTION_LAYER)`), which sits above the primary layer. **All
  connections paint above all elements**, whatever their nesting.

## 8. Nested elements and ARM ("automatic relationship management")

Preferences (`ED/preferences/PreferenceInitializer.java`, `ConnectionPreferences.java`,
`ConnectionsARMPreferencePage.java`):

| Pref | Default | Meaning |
|---|---|---|
| `USE_NESTED_CONNECTIONS` | true | master switch |
| `HIDDEN_RELATIONS_TYPES` | bits 0..10 = all 11 types | relation types whose connection is hidden when nested |
| `NEW_RELATIONS_TYPES` | `1<<9 \| 1<<8 \| 1<<7 \| 1<<6 \| 1<<5 \| 1<<1` | types offered when nesting creates a new relation |
| `NEW_REVERSE_RELATIONS_TYPES` | 0 | reverse-direction new relations |
| `CREATE_RELATION_WHEN_ADDING_NEW_ELEMENT_TO_CONTAINER` / `…MODEL_TREE_ELEMENT…` / `…MOVING_ELEMENT…` | true | when to prompt |

Bit map (`ConnectionPreferences.RELATION_KEYMAP`): composition `1<<9`, aggregation `1<<8`,
assignment `1<<7`, specialization `1<<6`, realization `1<<5`, triggering `1<<4`, flow `1<<3`,
serving `1<<2`, access `1<<1`, association `1<<0`, influence `1<<10`. So new relations by default
are composition, aggregation, assignment, specialization, realization and access.

Hiding rule (`DiagramModelUtils#shouldBeHiddenConnection`, applied through
`ED/diagram/editparts/NestedConnectionEditPartFilter.java`):
- An ArchiMate connection is hidden if its source is the **direct** parent of its target (or the
  other way round, `source == target.eContainer()`) and the relation type is in the hidden set.
- A plain connection between a direct parent and child is always hidden.
- A connection attached to a hidden connection is also hidden (recursive).
- Hidden connections stay in the model and are only filtered from the view. Grandparent nesting
  is **not** covered.

Creating relations on nesting: `ED/diagram/commands/CreateNestedArchimateConnectionsWithDialogCommand.java`
(a dialog asks the user to pick a valid type; details in [commands-and-editing.md](commands-and-editing.md)).

## 9. Viewpoints

- `IArchimateDiagramModel.viewpoint` is a string id from `archi/com.archimatetool.model/model/viewpoints.xml`
  (`""` = none). Example ids: `organization`, `application_cooperation`, `technology`, `layered`,
  `motivation`, `strategy`, `capability`, `value_stream`, `implementation_migration`, …
- `MODEL/viewpoints/ViewpointManager.java#isAllowedDiagramModelComponent`: a concept is allowed if
  the viewpoint allows its eClass. A connection is allowed only if its own type and both ends are allowed.
- Disallowed items are **ghosted**, not removed, when pref `VIEWPOINTS_GHOST_DIAGRAM_ELEMENTS`
  (default true) is on. The figure is set to disabled (`AbstractArchimateConnectionFigure#refreshVisuals`).
  For objects, `AbstractDiagramModelObjectFigure#getAlpha` returns `min(100, alpha)` and line alpha
  becomes 100 (see rendering.md).

### 9.1 Oracle-verified (Archi 5.10.0, jArchi 1.12.0, `tests/build-fixture-viewpoints.ajs`)

Fixtures: `tests/fixtures/expected/viewpoint-matrix.csv`, `viewpoint-main-view.archimate`,
`viewpoint-main-view.png` (see `tests/MODELS.md`).

**Viewpoint list.** `ViewpointManager.getAllViewpoints()` returns 26 entries: `NONE_VIEWPOINT`
(id `""`, name `None`) first, then the 25 viewpoints of `viewpoints.xml` sorted by name
(`String.compareTo`, so by display name, not id):

| # | id | name | # | id | name |
|---|---|---|---|---|---|
| 0 | `` | None | 13 | `organization` | Organization |
| 1 | `application_cooperation` | Application Cooperation | 14 | `outcome_realization` | Outcome Realization |
| 2 | `application_structure` | Application Structure | 15 | `physical` | Physical |
| 3 | `application_usage` | Application Usage | 16 | `product` | Product |
| 4 | `business_process_cooperation` | Business Process Cooperation | 17 | `project` | Project |
| 5 | `capability` | Capability Map | 18 | `requirements_realization` | Requirements Realization |
| 6 | `goal_realization` | Goal Realization | 19 | `resource` | Resource Map |
| 7 | `implementation_deployment` | Implementation and Deployment | 20 | `service_realization` | Service Realization |
| 8 | `implementation_migration` | Implementation and Migration | 21 | `stakeholder` | Stakeholder |
| 9 | `information_structure` | Information Structure | 22 | `strategy` | Strategy |
| 10 | `layered` | Layered | 23 | `technology` | Technology |
| 11 | `migration` | Migration | 24 | `technology_usage` | Technology Usage |
| 12 | `motivation` | Motivation | 25 | `value_stream` | Value Stream |

The names come from `$nl$/model/viewpoints.xml` (localised file). On this machine they are English.
`capability` and `resource` are named "Capability Map" and "Resource Map", so sorting by name and
sorting by id give the same order today, but only by coincidence; sort by name.

**Allowed concepts** (`Viewpoint.isAllowedConcept`, all 26 × 72 cells cross-checked between the jArchi
API and the Java method, 0 mismatches):
- An empty element list allows every element type, and an empty relationship list allows every relationship type.
  `viewpoints.xml` lists **no relationships at all**, so **every viewpoint allows all 11 relationship types**.
- `Junction` and `Grouping` are always allowed (`Viewpoint.defaultList`). `Location` is **not** in the default
  list; it is allowed only where a viewpoint names it (for example `application_cooperation`).
- Allowed element counts out of 61: None 61, layered 61, requirements_realization 49, implementation_migration 46,
  outcome_realization 44, product 27, business_process_cooperation 23, service_realization 22, technology_usage 21,
  application_usage 19, implementation_deployment 19, technology 16, application_cooperation 12, motivation 12,
  physical 11, project 9, goal_realization 7, information_structure 7, organization 7, stakeholder 7, strategy 7,
  application_structure 6, value_stream 6, capability 5, resource 5, migration 4. These counts include Junction and Grouping.
- The full matrix is the CSV. Beam should compile `viewpoints.xml` the same way (collections
  `$BusinessElements$` and the others expand to `ArchimateModelUtils.get*Classes()`) and test against the CSV cell by cell.

**File format.** Only the attribute changes. It is written **last** on the view element, after `id`
(EMF feature order: `name`, `id`, then `viewpoint`; `documentation`/`properties` are child elements):
```xml
<element xsi:type="archimate:ArchimateDiagramModel" name="Main View" id="id-6d5cd2f2424a4f7c931760487575e115" viewpoint="application_cooperation">
```
`""` (none) is the EMF default and is not written. The diff against `basic.archimate` is this one line.

**jArchi setter.** `view.viewpoint = "<id>"` maps through `ViewpointManager.getViewpoint(id)` and stores
`vp.getID()`. An **unknown id silently becomes `""` (None)** and no error is raised (verified:
`"no_such_viewpoint"` → getter `{id:"", name:"None"}`). The getter always returns `{id, name}` of the resolved viewpoint.
Source-only, not oracle-tested: a file whose `viewpoint` attribute holds an unknown id loads unchanged
(plain EMF string) and behaves as None, because `getViewpoint` falls back to `NONE_VIEWPOINT`.

**Ghosting** (pref `viewpointsGhostDiagramElements`, default true; with it off, `ArchimateDiagramPart` installs
`ViewpointEditPartFilter` and disallowed parts are **hidden** instead). `renderViewToFile` renders ghosting too.
Measured in `viewpoint-main-view.png` (Main View, viewpoint `application_cooperation`, scale 1, 805×640),
compared with the same view without a viewpoint in `specializations-main-view.png`:
- **Which figures are ghosted:** every ArchiMate figure whose element type is not allowed (here Customer, Buyer,
  Place Order, Order, App Server, Runtime). Notes and Groups are never ghosted (not ArchiMate components).
  A ghosted parent does not ghost an allowed child: Shop App inside the ghosted App Server is drawn normally.
  The allowed Junction stays solid black.
- **Which connections are ghosted:** a connection is ghosted if its relationship type is disallowed (never, see above)
  **or either end is ghosted** (`isAllowedDiagramModelComponent` recurses into source and target). Here: Customer→Buyer,
  Buyer→Place Order "performs", Place Order→Order, Place Order→Junction (the allowed Junction does not help) and
  Order Service→Place Order (allowed source, ghosted target). The realization Shop App→Order Service stays black.
- **Fill:** alpha `min(100, alpha)`, so default alpha 255 becomes 100 (39 %). Measured over white: `#ffffb5` →
  `#ffffe2`, custom `#ffcc00` → `#ffeb9b`, Node `#c9e7b7` → `#eaf6e3`. Nested ghosted figures composite over the
  ghosted parent (Runtime `#ddf1d2` = `#c9e7b7` at 100 over `#eaf6e3`). A gradient would use the same alpha.
- **Border:** lineAlpha 100 instead of 255; the derived border colour is unchanged and blended (`#d3d39f` → about `#eeeed5`).
- **Icon:** `ColorConstants.lightGray` (`#c0c0c0`) instead of the icon colour, painted at line alpha 100
  (measured darkest `#d4d4cb` over `#ffffe2`). Icons are still drawn, only faint.
- **Text:** grey instead of the font colour (darkest anti-aliased pixel about `#aeadaa`; normal text
  about `#10182d`). Whether an extra alpha applies can't be told from small anti-aliased glyphs. This fits draw2d's disabled text colour (`ColorConstants.buttonShadow`, `#a0a0a0` on Windows);
  draw2d is not in `sources/`, so the exact colour is measured, not cited.
- **Connections:** line, decorations and label grey. The assignment source dot is exactly `#a0a0a0`
  (`AssignmentConnectionFigure`: `ColorConstants.buttonDarker` when disabled). A 1 px line that was `#7f7f7f`/`#d4d4d4`
  (anti-aliased black) becomes `#cfcfcf`/`#efefef`, which is `#a0a0a0` at full alpha. The label "performs" is grey like
  object text. draw2d's disabled `Shape` painting adds a `buttonLightest` (white) copy offset by 1,1; it is invisible on a white background.
- For Beam: a ghosted figure = fill alpha `min(100, a)`, line alpha 100, icon `#c0c0c0`, text and connection
  colour `#a0a0a0` (system colours; Windows values).
- Connection ends are checked **recursively** (`isAllowedDiagramModelComponent` calls itself on source and
  target), so a connection attached to a ghosted connection is ghosted too.

**Outside the canvas** (source-only, `com.archimatetool.editor`):
- **Palette** (`ArchimateDiagramEditorPalette.isAllowedConceptForViewpoint`, pref `viewpointsHidePaletteElements`,
  default true): element entries whose type is not allowed are left out, and a layer group with no entry left is
  not added at all. Relationships (always allowed), Junction, Note, Group, Legend and the plain connection stay.
  Element specializations are filtered by their concept class. `updateViewpoint()` rebuilds the palette when
  the viewpoint changes.
- **Model tree** (`TreeViewpointFilterProvider.getTextColor`, pref `viewpointsFilterModelTree`, default true):
  while a diagram editor is active, concepts of the same model are drawn in grey `RGB(128,128,128)`:
  elements whose type the active view's viewpoint does not allow, and relationships whose **source or target**
  type is not allowed (the relationship's own type is not checked). No active editor = no greying.
- The magic connector's element menu (pref `viewpointsHideMagicConnectorElements`), `NewElementHandler` and the
  nested-relation dialogs also offer only allowed types.
- **Viewpoint select** (`ViewpointSection`): a read-only combo with all 26 viewpoints by name, for ArchiMate
  views only (not on a view reference). One `EObjectFeatureCommand` per selected view, label "Viewpoint".

> **Beam (2026-10-14):** ghosting (`view.rs`, recursive ends), palette filter (`palette.ts filterPalette`),
> tree greying (`viewpoints::greyed_in_tree`), inspector select. Tests: `viewpoints_oracle.rs`,
> `web/e2e/viewpoints.spec.ts`.

- `SketchModel.background` (int, default 1) selects the sketch background
  (pref `SKETCH_DEFAULT_BACKGROUND = 1`). I didn't check what the values look like.

## 10. Implementation checklist for the Rust core

1. Keep coordinates relative. Compute absolute positions by summing ancestors, after resolving `-1` sizes.
2. Store bendpoints as-is (4 ints) and compute positions with the weighted formula above. Never store absolute positions.
3. A connection's XML home is under its source object, and the source can be a connection.
4. Paint order: children in list order, depth first, then all connections on top.
5. Apply ARM hiding (direct parent/child only) at render time and leave the model unchanged.

> **Beam (2026-10-13):** the hiding rule is implemented in `crates/archimate-core/src/view.rs`
> (direct parent/child, all 11 types, recursive for attached connections). It was found by looking
> at a Playwright screenshot: the nested Composition App Server → Runtime was drawn as a stray line.

## 11. New Groups, Notes and plain connections (palette defaults, oracle-verified)

Verified 2026-10-14 with `tests/build-fixture-structure.ajs` → `tests/fixtures/expected/structure.archimate`
(Archi 5.10.0, jArchi 1.12.0, fresh workspace preferences). jArchi's `view.createObject("group"|"note")` and
`view.createConnection(a, b)` use `ED/diagram/ArchimateDiagramModelFactory#getNewObject` (jArchi
`dom/model/ModelFactory.java#createDiagramObject` / `#createDiagramConnection`), the same factory as the palette.

| | Group | Note | Plain connection |
|---|---|---|---|
| `name` | `"Group"` (`ArchiLabelProvider.getDefaultName`) | none (attribute absent) | none |
| size with `-1, -1` | 400 × 140 | 185 × 80 | – |
| `textAlignment` written | `1` (LEFT) | `1` (LEFT) | not written (2 = EMF default) |
| `textPosition` | not written (0 = TOP) | not written (0) | not written |
| `fillColor` | not written; jArchi getter shows `#d2d7d7` | not written; getter shows `#ffffff` | – |
| `gradient`, `lineColor`, `deriveElementLineColor` | not written (defaults) | not written | not written |
| `xsi:type` | `archimate:Group` | `archimate:Note` | **none** |

Colours are only written when the preference `SAVE_USER_DEFAULT_COLOR` is on (`ColorFactory.setDefaultColors`); by
default the file has no `fillColor`, and the renderer uses `ColorFactory.getDefaultFillColor`.

Exact XML (IDs shortened):
```xml
<folder name="Team Views" id="…">
  <element xsi:type="archimate:ArchimateDiagramModel" name="Overview" id="…">
    <child xsi:type="archimate:Group" id="g" name="Group" textAlignment="1">
      <bounds x="20" y="20" width="400" height="140"/>
      <child xsi:type="archimate:DiagramObject" id="c" archimateElement="…">
        <bounds x="20" y="40" width="120" height="55"/>
        <sourceConnection xsi:type="archimate:Connection" id="r" source="c" target="b" archimateRelationship="…"/>
      </child>
    </child>
    <child xsi:type="archimate:Note" id="n" textAlignment="1">
      <bounds x="500" y="20" width="185" height="80"/>
      <sourceConnection id="p" source="n" target="b"/>
      <content>First line
Second line</content>
    </child>
    <child xsi:type="archimate:DiagramObject" id="b" targetConnections="r p" archimateElement="…">
      <bounds x="300" y="300" width="120" height="55"/>
    </child>
  </element>
</folder>
```

Ordering rules visible here:
- Diagram components write **`id` before `name`** (`DiagramModelComponent` eSuperTypes: Identifier, Cloneable, Adapter,
  Nameable, …). Concepts and folders write `name` before `id`.
- In a Note, `sourceConnection` comes **before** `content`; `content` is a child element, with the newline written raw
  (CRLF on disk, like the rest of the file).
- `targetConnections` lists connections in connect order (here ArchiMate connection, then the plain one).
- A user folder has no `type` attribute. Inside a folder, sub-`folder`s come before `element`s, so "Team Views" is written
  before "Main View". A new view written by `createArchimateView` has no `viewpoint` attribute.
- `folder.add(concept)` moves the concept into the user folder unchanged (same id, documentation kept).
- Deleting a view or a user folder (jArchi `FolderProxy.delete` deletes the children first, then
  `DeleteFolderObjectCommand`) leaves no trace in the file.

## 12. Images and specialization images (oracle-verified)

Oracle: `tests/build-fixture-specializations.ajs` → `tests/fixtures/expected/specializations.archimate`
(ZIP) and `specializations-main-view.png` (render at 100%). Byte format: [file-format.md §4.1–4.2](file-format.md).

**Constants**

| Constant | Values | Default (omitted in the file) |
|---|---|---|
| `imagePosition` (EMF attribute on `IIconic`: DiagramObject, Group, Note, DiagramModelReference) | `0` TOP_LEFT, `1` TOP_CENTRE, `2` TOP_RIGHT, `3` MIDDLE_LEFT, `4` MIDDLE_CENTRE, `5` MIDDLE_RIGHT, `6` BOTTOM_LEFT, `7` BOTTOM_CENTRE, `8` BOTTOM_RIGHT, `9` FILL (`MODEL/IIconic.java`) | `2` TOP_RIGHT |
| `imageSource` (`<feature>` on DiagramObject only) | `0` PROFILE, `1` CUSTOM (`MODEL/IDiagramModelArchimateObject.java`) | `0` PROFILE |
| `iconVisible` (`<feature>`) | `0` if no image, `1` always, `2` never | `0` |

**Which image a figure draws** (`ED/diagram/figures/IconicDelegate.java#getImagePath`):
- DiagramObject with `imageSource == PROFILE` (default): the **primary profile's** `imagePath`
  (`getPrimaryProfile()` = first entry of `profiles`), or nothing. The figure's own `imagePath` is ignored
  (but kept in the file).
- DiagramObject with `imageSource == CUSTOM`, and Group/Note/Reference: the object's own `imagePath`.
- A profile without an image (VIP) changes nothing visually: the normal type icon is drawn.
- With `iconVisible` 0 (default) the ArchiMate type icon is hidden whenever an image is drawn
  (render: Shop App shows the red circle instead of the component icon; Order Service has no service icon).

**Placement** (`IconicDelegate#drawIcon`): the image is drawn at its **pixel size** (no scaling for
element figures: `MAX_IMAGESIZE = -1`) inside the figure bounds, clipped to the figure:
- left column `x = area.x + leftOffset`, centre `x = area.x + (area.w - imgW)/2`, right
  `x = area.x + area.w - imgW + rightOffset`; rows the same with `y`, `topOffset`, `bottomOffset`.
  Offsets are 0 except where a figure sets them (Group/Grouping tab height as `topOffset`, per-figure
  `drawIconImage(…, offsets)` calls; check the figure class before porting).
- `FILL` (9): "cover" fill. Scale so the image covers the figure keeping its aspect ratio, centred, clipped:
  `newW = imgRatio < figRatio ? fig.w : fig.h * imgRatio`, `newH = imgRatio < figRatio ? fig.w / imgRatio : fig.h`.
  For FILL with no children, the figure's default size is the image's size (§3).
- **Area and offsets per figure** (recorded for all types, `tests/fixtures/expected/figure-images.txt`; Beam: `web/src/notation/image.ts`).
  `rect` = the bounds after `applyLineWidthOffset` (1 px smaller for a 1 px line):
  - rectangles with icon, notes with a rectangle border, view references, objects/contract/product type 1: `rect`; motivation
    type 0: `rect` inset by 5; everything else the bounds, with:
  - type 1: Process top/bottom `h/5+1`, right `w*0.2`; Function top/bottom `h/5` (corners at the bottom `h/5/3`); Service inset by a sixth
    of the arc `(min(h, w*8/10), h)`; Application Component left 20; Node without the 14 px edges; Device inset 3 above its foot;
    Value corners by a sixth; Value Stream left/right by its point; tabbed Group and Grouping below the tab.
  - FILL covers the bounds (`rect` where the area is `rect`). The image is drawn over the fill and under outline, icon and text.
- Render evidence: Order Service (640,300 120×55) with the 48×24 image at BOTTOM_RIGHT shows the blue
  rectangle flush with the bottom-right corner, drawn over the rounded border. Shop App's 32×32
  circle sits flush top-right.

**DiagramModelImage** (`ED/diagram/figures/diagram/DiagramImageFigure.java`): the image is **stretched**
to the full bounds (no aspect ratio); with no image a landscape placeholder icon is centred. An outline is
drawn only if `borderColor` is set (and lineStyle is not NONE). The palette default is 200×150, no
`borderColor`, no name. It is not `IIconic` (no `imagePosition`). jArchi cannot create one
(`createObject` supports note/legend/group only; see error-log 2026-10-14 and
[../patterns.md](../patterns.md) "EMF object behind a proxy").

> **Beam (2026-10-14):** `crates/archimate-core/src/anchors.rs` implements §5.1: OrthogonalAnchor for every figure
> except Junctions (EllipseAnchor), corner arcs per `getCornerDimension` (20×20 for the rounded type-0 figures of
> processes, functions, interactions, events, services, capabilities, courses of action, value streams and work packages;
> `(min(h, w·8/10), h)` for the service shape; the full size for the Value ellipse), LineConnectionAnchor midpoints,
> connection-figure bounds with Archi's decorations (template bounds grown by 1, ball 7×7) and an estimated label box,
> relative bendpoints with a float weight and `1.0 - weight` in double, floored. `tests/anchors_oracle.rs` checks all
> six connections of `conn-to-conn.archimate` point for point.
