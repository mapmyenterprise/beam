# Archi rendering (figures, colours, fonts, connection decorations)

Reference: Archi `release_5.10.0`. Paths are relative to `sources/`.
`ED = archi/com.archimatetool.editor/src/com/archimatetool/editor`, `FIG = ED/diagram/figures`.
Archi draws with GEF/Draw2d on SWT `Graphics`. Draw2d classes (`PolygonDecoration`,
`PolylineDecoration`, `ChopboxAnchor`, `XYLayout`, `TextFlow`) are **not** in `sources/`, so their
defaults below come from Draw2d's documented behaviour and are marked *(Draw2d)*.
Model side (bounds, bendpoints, z-order): [diagram-model.md](diagram-model.md).

## 1. Figure lookup

The element/relationship → figure class mapping lives in each UI provider's `createEditPart()`
(`ED/ui/factory/**/<Type>UIProvider.java`, e.g. `AbstractServiceUIProvider` →
`new ArchimateElementEditPart(ServiceFigure.class)`).

| Figure (`FIG/elements/`) | Used for |
|---|---|
| `ServiceFigure`, `ProcessFigure`, `FunctionFigure`, `InteractionFigure`, `EventFigure`, `InterfaceFigure`, `CollaborationFigure` | all Business/Application/Technology variants (via `Abstract*UIProvider`) |
| `ObjectFigure` | BusinessObject, DataObject. `ContractFigure` extends it |
| `ApplicationComponentFigure`, `ArtifactFigure`, `NodeFigure`, `DeviceFigure`, `SystemSoftwareFigure`, `CommunicationNetworkFigure`, `PathFigure`, `EquipmentFigure`, `FacilityFigure`, `DistributionNetworkFigure`, `MaterialFigure` | one each |
| `BusinessActorFigure`, `BusinessRoleFigure`, `ProductFigure`, `RepresentationFigure`, `LocationFigure`, `GroupingFigure`, `JunctionFigure` | one each |
| `StakeholderFigure`, `DriverFigure`, `AssessmentFigure`, `GoalFigure`, `OutcomeFigure`, `PrincipleFigure`, `RequirementFigure`, `ConstraintFigure`, `MeaningFigure`, `ValueFigure` | motivation (`AbstractMotivationFigure`) |
| `ResourceFigure`, `CapabilityFigure`, `ValueStreamFigure`, `CourseOfActionFigure` | strategy |
| `WorkPackageFigure`, `DeliverableFigure`, `PlateauFigure`, `GapFigure` (+ `EventFigure` for ImplementationEvent) | implementation & migration |
| `FIG/diagram/GroupFigure`, `NoteFigure`, `DiagramModelReferenceFigure`, `DiagramImageFigure`, `LegendFigure` | non-ArchiMate objects |
| `FIG/connections/*ConnectionFigure`, `FIG/diagram/LineConnectionFigure` | relationships / plain connections |

## 2. Default sizes

| What | Value | Source |
|---|---|---|
| ArchiMate element | 120 × 55 (prefs `DEFAULT_ARCHIMATE_FIGURE_WIDTH/HEIGHT`) | `ED/preferences/PreferenceInitializer.java`, `AbstractArchimateElementUIProvider#getDefaultUserPreferenceSize` |
| Base fallback | 120 × 55 | `ED/ui/factory/IGraphicalObjectUIProvider.java#defaultSize()` |
| Function / Principle, figure type 1 | `min(w,h)` square = 55 × 55 | `AbstractFunctionUIProvider`, `PrincipleUIProvider` |
| Junction 15×15 · Group/Grouping 400×140 · Note 185×80 · Legend 210×320 · Image 200×150 · Diagram ref 120×55 | | see [diagram-model.md](diagram-model.md) §3 |

Size resolution for `-1` bounds: `AbstractDiagramModelObjectFigure#getDefaultSize` (diagram-model.md §3).

## 3. Colours

### 3.1 Default fill colour

Lookup order (`ED/ui/ColorFactory.java#getDefaultFillColor`):
1. the object's `fillColor` attribute (`"#rrggbb"`, parsed by `convertStringToRGB`);
2. the user preference `"defaultFillColor" + eClass.getName()`;
3. the preference *default* (a product customisation file);
4. `IGraphicalObjectUIProvider#getDefaultColor()`, else white.

| Group | RGB | Hex | Element types (provider → constant in `AbstractArchimateElementUIProvider`) |
|---|---|---|---|
| Business | 255,255,181 | `#ffffb5` | Actor, Role, Collaboration, Interface, Process, Function, Interaction, Event, Service, Object, Contract, Representation, Product |
| Application | 181,255,255 | `#b5ffff` | Component, Collaboration, Interface, Function, Interaction, Process, Event, Service, DataObject |
| Technology (incl. physical) | 201,231,183 | `#c9e7b7` | Node, Device, SystemSoftware, TechCollaboration/Interface/Path/CommunicationNetwork, Tech Function/Process/Interaction/Event/Service, Artifact, Equipment, Facility, DistributionNetwork, Material |
| Motivation | 204,204,255 | `#ccccff` | Stakeholder, Driver, Assessment, Goal, Outcome, Principle, Requirement, Constraint, Meaning, Value |
| Strategy | 245,222,170 | `#f5deaa` | Resource, Capability, ValueStream, CourseOfAction |
| Impl & Migration | 255,224,224 | `#ffe0e0` | WorkPackage, Deliverable, ImplementationEvent, Plateau, Gap |
| Location | 237,207,226 | `#edcfe2` | `LocationUIProvider.defaultColor` |
| Grouping | 255,255,255 | `#ffffff` | `GroupingUIProvider.defaultColor` |
| Junction | 0,0,0 | `#000000` | `JunctionUIProvider#getDefaultColor` (fill **and** line black) |
| Group (visual) | 210,215,215 | `#d2d7d7` | `diagram/GroupUIProvider` |
| Diagram reference | 220,235,235 | `#dcebeb` | `diagram/DiagramModelReferenceUIProvider` |
| Note, Image, other | 255,255,255 | `#ffffff` | `AbstractGraphicalObjectUIProvider.defaultColor` |

Line 31 of `AbstractArchimateElementUIProvider.java` is empty: there's no separate "physical" colour.

### 3.2 Line colours

- **Figures** (`AbstractDiagramModelObjectFigure#getLineColor`, every diagram object: elements, groups,
  notes, view references): if the object's feature `deriveElementLineColor` (default **true**,
  `IDiagramModelObject.FEATURE_DERIVE_ELEMENT_LINE_COLOR_DEFAULT`; in 5.10 there is no preference any more,
  only this per-object feature, set by "Derive from fill colour" in the line colour's menu) →
  `ColorFactory.getDerivedLineColor(fill)`, and a stored `lineColor` is ignored:
  ```java
  float contrastFactor = 0.7f;
  new RGB((int)(r * contrastFactor), (int)(g * contrastFactor), (int)(b * contrastFactor));
  ```
  Otherwise use `lineColor`, then the preference `DEFAULT_ELEMENT_LINE_COLOR`, then the provider's
  `getDefaultLineColor()` = **(92,92,92)** (`AbstractGraphicalObjectUIProvider.defaultLineColor`).
  Junction gives black.
- **Connections** (`AbstractDiagramConnectionFigure#setLineColor`): use `lineColor`, then the
  preference `DEFAULT_CONNECTION_LINE_COLOR`, then the provider value = **black**
  (`AbstractArchimateRelationshipUIProvider`, `DiagramConnectionUIProvider`). A selected or
  feedback connection is drawn in `(0,0,255)` with width+1, but only when pref
  `SHOW_SELECTED_CONNECTIONS` is on (default false).
- Derived line colours with Java float math (I checked these by evaluating the same float-precision
  expression): business `#b2b27e`, application `#7eb2b2`, technology `#8ca180`,
  motivation `#8e8eb2`, strategy `#ab9b77`, impl/migration `#b29c9c`, location `#a5909e`,
  white `#b2b2b2`, group `#939696`, diagram ref `#9aa4a4`.
- **Darker shade** for secondary faces (component nubs, node box side, group tab):
  `ColorFactory.getDarkerColor(c)` = each channel `(int)(c * 0.9f)`.
- **Font colour**: `fontColor` or black for figures and connection labels (`setFontColor`, `setLabelFontColor`).
- **Icon colour**: feature `iconColor` or black. Light grey when disabled (`getIconColor`).

### 3.3 Alpha and gradient

- `alpha` (fill, 0–255, default 255) and `lineAlpha` (feature, default 255) feed `graphics.setAlpha(...)`
  before fill and outline respectively, e.g. `FIG/RectangleFigureDelegate.java#fill/#drawOutline`.
  Viewpoint-ghosted (disabled) figures use `min(100, alpha)` fill alpha and lineAlpha 100
  (`AbstractDiagramModelObjectFigure#getAlpha/#getLineAlpha`). The icon image is always drawn at alpha 255.
  The vector type icon (actor, role, …) of a ghosted figure is light grey and painted at line alpha 100, so it is faint.
  Measured colours of ghosted figures, text and connections: [diagram-model.md §9.1](diagram-model.md).
- `gradient` (feature, default `-1` none, pref `DEFAULT_GRADIENT`): `FIG/FigureUtils.java#createGradient`
  makes a linear gradient from the fill colour to **white**, with the same alpha at both ends. The far
  end is pushed 15 % beyond the figure so it never reaches pure white:

| value | Direction | from → to |
|---|---|---|
| 0 | TOP | `(x, y)` → `(x, bottom + 0.15·h)` |
| 1 | LEFT | `(x, y)` → `(right + 0.15·w, y)` |
| 2 | RIGHT | `(right, y)` → `(x − 0.15·w, y)` |
| 3 | BOTTOM | `(x, bottom)` → `(x, y − 0.15·h)` |

SVG: `<linearGradient gradientUnits="userSpaceOnUse">` with these coordinates, `stop-color` fill → `#fff`.

### 3.4 Outline offset, line width and line style

- `AbstractDiagramModelObjectFigure#applyLineWidthOffset`: on screen at 100 % with width 1 the rect is
  shrunk by `(-1,-1)`, so the outline sits inside `[x, x+w-1]`. For even widths it shrinks by `w/2`.
  For odd widths >1 it translates by `w/2` and resizes by `-w`. For non-SWT graphics (the SVG export)
  it does nothing. In SVG, use `x+0.5, y+0.5, w-1, h-1` for a 1-px stroke.
- Element `lineStyle` (`setLineStyle`): solid; dashed `[8,4]`; dotted `[2,4]`; `NONE (3)` = no outline.
  `GroupingUIProvider` defaults it to **dashed**. Everything else defaults to solid
  (`AbstractGraphicalObjectUIProvider#getDefaultFeatureValue`).
- `lineWidth` (default 1) applies to both elements and connections.

## 4. Figure types (alternate figures) and corner icons

`IDiagramModelArchimateObject.getType()` (0 or 1) chooses the shape. Every element provider has
`hasAlternateFigure() == true` (`AbstractArchimateElementUIProvider`). Pattern
(`FIG/elements/NodeFigure.java`):
```java
public IFigureDelegate getFigureDelegate() {
    return getDiagramModelArchimateObject().getType() == 0 ? fFigureDelegate1 /*Rectangle*/ : fFigureDelegate2 /*Box*/;
}
protected void drawFigure(Graphics g) { super.drawFigure(g); if(type == 0) drawIcon(g); }
public int getIconOffset() { return type == 0 ? 20 : 0; }   // text inset for the icon
```
- **Type 0** = "box with small icon": a rectangle (`RectangleFigureDelegate`) or a rounded rectangle
  with arc 20×20 (`RoundedRectangleFigureDelegate`: Process, Function, Event, Service, Capability,
  CourseOfAction). Motivation elements use the cut-corner octagon from
  `AbstractMotivationFigure#createFigurePath` (INSET = 10). The type-specific glyph is drawn in the top-right corner.
- **Type 1** = the full ArchiMate notation shape, for example `BoxFigureDelegate` (Node: a 3-D box with
  `EDGE_SIZE = 14` and the darker colour on the top and right faces), `ServiceFigureDelegate` (a "pill" with
  `arc = (min(h, 0.8·w), h)`), `ProcessFigureDelegate`, `CylinderFigureDelegate` (Role),
  `ParallelogramFigureDelegate` (Constraint), `ApplicationComponentFigure` (custom path: body indented by 10, two
  20×13 nubs at y+10 and y+30 filled with the darker colour).
  Exceptions: Grouping type 0 = rectangle, type 1 = tabbed. Junction has no types.
- **Corner icons are vector glyphs, not bitmaps.** Each figure has a static `IIconDelegate.drawIcon(graphics, fg, bg, Point origin)`,
  and the origin comes from `getIconOrigin()`, e.g. ApplicationComponent `(right-14, y+19)`,
  BusinessActor `(right-11, y+4)`, Node `(right-18, y+8)`, Service `(right-20, y+7)`, Process `(right-18, y+10)`.
  Glyphs use line width 1, antialiasing and the icon colour. Copy the path code per figure from
  `FIG/elements/*Figure.java` (`iconDelegate` field). The same delegates draw the relationship icons
  (`FIG/connections/*#getIconDelegate`, 13×13 px).
- The PNG icons in `archi/com.archimatetool.editor/img/archimate/*.png` (+ `@2x`) belong to the
  palette, the model tree and the legend (`ED/ui/IArchiImages.java`, `ARCHIMATE_IMGPATH = "img/archimate/"`).
  They don't appear on the canvas.
- The user image (`imagePath`, `imagePosition`) is drawn by `FIG/IconicDelegate.java#drawIcon`. It's clipped
  to the figure, uses the 3×3 positions with offsets, and `FILL` (9) scales it to cover the figure (aspect fill, centred).
- Feature `iconVisible`: 0 = show the glyph only if there's no image, 1 = always, 2 = never (`isIconVisible`).

## 5. Text

- Constants: `ITextPosition` TOP 0 / CENTRE 1 / BOTTOM 2. `ITextAlignment` LEFT 1 / CENTER 2 / RIGHT 4.
- Defaults: elements use CENTER + TOP (prefs `DEFAULT_ARCHIMATE_FIGURE_TEXT_ALIGNMENT/POSITION`).
  Group, Grouping, Note and Sticky use LEFT. Connections use CENTER alignment and MIDDLE position.
- Layout (`FIG/AbstractTextControlContainerFigure.java`): a Draw2d `TextFlow` in a `FlowPage`, inside a `GridLayout`
  with **4 px** margins (`getTextControlMarginWidth/Height`). `TextPositionDelegate` maps position to
  vertical `SWT.TOP/CENTER/BOTTOM` and alignment to horizontal grid alignment. Word wrap comes from pref
  `ARCHIMATE_FIGURE_WORD_WRAP_STYLE = 1` (0 = Hard, 1 = **Soft**, 2 = Truncated per `ED/preferences/DiagramAppearancePreferencePage.java` `WORD_WRAP_STYLES` + `messages.properties`; passed to Draw2d `ParagraphTextLayout`).
- Icon inset: when the position is TOP and the icon is visible, the text box is narrowed by
  `iconOffset − 4` on both sides for CENTER, or on the right only for RIGHT (`calculateTextControlBounds`).
  Several figures override this (Box: `+EDGE_SIZE` top, ApplicationComponent type 1: `x += 18`).
- Text is `TextRenderer.getDefault().render(obj, name)` (label expressions; renderers in `ED/ui/textrender/`, e.g. `NameRenderer`, `PropertiesRenderer`, `IfRenderer`).
- Connection label (`FIG/connections/AbstractDiagramConnectionFigure.java#setLabelLocator`):
  at SOURCE/TARGET a `ConnectionEndpointLocator`; at MIDDLE a `ConnectionLocator(MIDDLE)` with
  `relativePosition`, gap 5. Pref `CONNECTION_LABEL_STRATEGY` defaults to **CLIPPED**: the line is clipped
  around the label rectangle expanded by 1 px horizontally (`clipTextLabel`), so the label looks
  "cut into" the line. Influence appends `strength` (`InfluenceConnectionFigure#setText`).
  - *Middle:* the middle point for an odd number of points, else the middle of the **middle segment** (not of the line's
    length). An offset moves the label out by half its size + 5; it has no effect at the source or target.
  - *Source/target:* 14 px along the line from its end and 4 px to the right of or below it. The side of the figure the
    line leaves from decides the direction, split by the figure's diagonals; the slope of the end segment is
    limited to ±45° and counts as 1 for a segment across that direction. On a connection the owner's box is that connection's bounds.
  - The label does not wrap. Measured: `tests/fixtures/expected/connection-labels.txt`; Beam: `anchors.rs` `label_spot` (backlog 105).

### Default font (`ED/ui/FontFactory.java#getDefaultViewOSFontData`)

| OS | Font |
|---|---|
| Windows | `Segoe UI`, 9 pt, normal (scaled when DPI ≠ 96) |
| Linux / other | `Sans`, 9 pt |
| macOS | `Lucida Grande`, 12 pt (9 pt if `FONT_SCALING`) |

The model's `font` attribute is an SWT `FontData` string (`"1|Segoe UI|9.0|0|WINDOWS|…"`), and
`""`/null means default (pref `DEFAULT_VIEW_FONT`). At 96 DPI, 9 pt is 12 px.

## 6. Connections

Base: `RoundedPolylineConnection extends PolylineConnection`. Prefs `USE_LINE_CURVES` and
`USE_LINE_JUMPS` both default to **true** (`PreferenceInitializer`).
- Curves: each bendpoint becomes an arc of radius `min(14, seg/2)` approximated with 6 segments
  (`CURVE_MAX_RADIUS = 14`, `MAX_ITER = 6`).
- Jumps: where this segment crosses another connection's segment (and is "steeper", `angle > con_angle`),
  it draws a half circle of radius 5 (`JUMP_MAX_RADIUS`). Not within 5 px of any end point.
- All points are integers (arc points rounded, crossings cut), hence the slightly angular arcs. Crossings are looked
  for against the other connections' *routed* points, not their arcs; a connection does not jump over itself.
  Angles are taken modulo 180°, so the direction of a line does not matter. Labels, handles and anchors use the routed points.
- Beam: `web/src/line-path.ts` (backlog 104), equal to Archi in all 129 lines of `tests/fixtures/expected/line-curves.txt`.
- Decorations are child figures placed at the end point and rotated towards the adjacent point. The
  line is not shortened, so filled decorations simply cover it.

*(Draw2d)* `PolygonDecoration` / `PolylineDecoration` default template = triangle `(0,0) (-1,1) (-1,-1)`,
default scale `(7,3)`, i.e. a 7 px long, 6 px wide arrow. `PolygonDecoration` fills with its
background colour, which falls back to the connection's foreground (line) colour.

| Relationship (`FIG/connections/`) | Line | Source end | Target end |
|---|---|---|---|
| Composition | solid | `PathDrawnPolygonDecoration`, template `(0,0)(-2,2)(-4,0)(-2,-2)` × scale `(5,3)` → diamond 20 long × 12 wide, **filled with line colour** | – |
| Aggregation | solid | same diamond, `fillShape` uses **white** (hollow) | – |
| Assignment | solid | `BallEndpoint`: filled circle radius 3 (7×7) in line colour, centre pulled back 3 px from the end | `PolygonDecoration()` default filled arrow |
| Realization | dash `{2}` | – | `PolygonDecoration` scale `(10,7)`, **white** fill (hollow triangle 10×14) |
| Specialization | solid | – | same hollow triangle `(10,7)` |
| Serving | solid | – | `PolylineDecoration()` open arrow `(7,3)` |
| Access | dash `{2}` | READ (1) and READ_WRITE (3): open arrow at **source** | WRITE (0, default) and READ_WRITE: open arrow at target. UNSPECIFIED (2) has none |
| Influence | dash `{6,3}` | – | open arrow `PolylineDecoration()` |
| Triggering | solid | – | filled `PolygonDecoration()` |
| Flow | dash `{6,3}` | – | filled `PolygonDecoration()` |
| Association | solid | – | when `directed`: `PolylineDecoration` template `(0,0)(-1,-1)` scale `(9,4)`, a **half arrow** (one barb) |

Access type values are from `IAccessRelationship` (`WRITE_ACCESS` is also the `default:` branch,
`AccessConnectionFigure#refreshVisuals`). Dashes use `setLineStyle(SWT.LINE_CUSTOM); setLineDash(new float[]{…})`
(SWT pixel units; I haven't checked how they scale with line width).

Junction arrows: when the end object is a Junction whose feature `hideJunctionArrows` is true,
Assignment, Access, Flow, Influence, Realization, Serving and Triggering drop the decoration at that end
(`AbstractArchimateConnectionFigure#usePlainJunctionTargetDecoration/SourceDecoration`).

Plain connections (`FIG/diagram/LineConnectionFigure.java`, `type` bit flags): filled arrow scale `(10,6)`,
hollow `(10,7)` with a white background, line arrow `(8,5)`. Dashed `{4}`, dotted `{1,4}`.
When several flags of one group are set, filled wins over line over hollow, and dashed over dotted. Dash lengths are
pixels: they do not grow with the line width, and arrowheads do not either.

## 7. Junction, Group, Note

- **Junction** (`FIG/elements/JunctionFigure.java#paintFigure`): AND → `fillOval(bounds)` in the fill colour
  (black) at `alpha`. OR → oval outline only (`FigureUtils.drawOvalPath`) in the line colour at `lineAlpha` with
  `lineWidth`, using bounds after `applyLineWidthOffset`. No text. `EllipseAnchor`.
  - The type is the element's `type` attribute: `IJunction.AND_JUNCTION_TYPE` is `""` (never written), OR is
    `"or"`; anything else draws as AND (`default:` branch). jArchi reads and writes it as `junctionType`
    `"and"`/`"or"`.
  - The OR line colour follows §3.2: derived from the fill (black → black, red → `#b20000`); with
    `deriveElementLineColor` false it is `lineColor`, else `JunctionUIProvider.getDefaultLineColor()` = black.
  - In SVG the outline of a `w × h` junction with line width `lw` is an ellipse at the centre with radii
    `(w − lw)/2`, `(h − lw)/2` (a 15 px junction: r = 7). The hollow inside still selects it (Archi hit-tests
    the bounds; SVG needs `pointer-events="visible"`).
  - Not resizable: `JunctionUIProvider` creates a `LeafEditPart`, whose `NonResizableEditPolicy` shows no resize
    handles and returns no command for GEF's `REQ_RESIZE`, so Match Width/Height/Size skip it (it can still be
    the reference). Move and align work.
  - Verified against Archi's rendering: `tests/build-fixture-notation-extras.ajs`, view "Junctions"
    (`tests/fixtures/notation/extras-junctions.png`).
- **Group** (`FIG/diagram/GroupFigure.java`): TABBED (default) = tab `tabWidth = max(w/2, textWidth+8)`
  (capped at w) × `tabHeight = max(18, fontHeight)`. The tab is filled with the darker colour and the body
  `(x, y+tabH, w, h-tabH)` with the fill colour. RECTANGLE = a plain rectangle.
- **Grouping** (`FIG/elements/GroupingFigure.java`): same idea, but `tabWidth = w/1.4`, both parts use the
  fill colour, and the outline is dashed by default.
- **Note** (`FIG/diagram/NoteFigure.java`): DOGEAR = path with the bottom-right corner cut by 13 px.
  RECTANGLE, or NONE (the fill over the whole bounds, no border). Only DOGEAR paints the gradient. Text uses soft wrap, LEFT/TOP by default.
- **Diagram reference**: a rectangle plus the diagram-type glyph at `(right-18-lineWidth, y+6)`, text inset 22. The glyph
  depends on the referenced view's class and has fixed colours (`ArchimateDiagramModelIconDelegate`,
  `SketchModelIconDelegate`, `CanvasModelIconDelegate`); there is no `iconColor`. The figure's name is the view's
  (`DiagramModelReference.getName/setName`), and Properties shows the view (`DiagramModelReferenceEditPart.getAdapter`).

## 8. SVG export plugin (reference implementation)

`archi/com.archimatetool.export.svg/src/com/archimatetool/export/svg/`: `AbstractExportProvider#initialiseGraphics`
paints the **same Draw2d figures** onto Apache Batik `SVGGraphics2D`, through `GraphicsToGraphics2DAdaptor`
(Graphiti) and `ExtendedGraphicsToGraphics2DAdaptor`. Text is exported as shapes by default (`textAsShapes = true`)
and fonts aren't embedded. The viewport is the diagram's minimum bounds + 10 px margin
(`getViewportBounds`), and `SVGExportProvider` sets the `viewBox`. Exporting a sample model from Archi
(File → Export → View as SVG) gives pixel-exact golden files to diff our renderer against. Note that
`applyLineWidthOffset` is skipped there, so strokes are centred on the geometry.

## 9. Things a Rust/SVG renderer has to copy

1. Fill = attribute or the per-layer default above. Line = `fill × 0.7f` (derived, on by default) or explicit/default.
2. Figure type 0/1 per element: type 0 = (rounded) rect or octagon + vector corner glyph, type 1 = notation shape.
3. Connection decorations exactly as in the table in §6, plus line curves (r ≤ 14) and line jumps (r = 5), both on by default.
4. Labels: Segoe UI 9 pt / 12 px, 4 px padding, TOP/CENTER default, clipped connection labels.
5. Paint all connections after all objects ([diagram-model.md](diagram-model.md) §7).

## 10. Status in Beam (2026-10-13)
- `web/src/notation/`: all 60 element figures (type 0 body + corner icon, type 1 notation shape,
  type-1 text areas) translated from `FIG/elements/*Figure.java`; `business.ts` holds the figure
  classes Archi shares across layers (`shared`), reused by `technology.ts` and `other.ts`.
- `web/src/render.ts`: per-layer default fills, derived line colour (×0.7f), darker (×0.9f), Segoe UI
  12 px, 4 px text margin, TOP/CENTER default, icon text inset, soft wrap that splits long words like
  Draw2d ("Representatio" / "n"); Group tab, Note dog-ear; connection decorations from the Draw2d
  templates in §6 (incl. access variants, directed association, influence strength); clipped labels.
- **Visual oracle:** `tests/build-fixture-notation.ajs` has real Archi render 4 views to
  `tests/fixtures/notation/*.png|svg` (150 % scale on this machine); `web/e2e/notation.spec.ts`
  screenshots Beam at the same scale. Compared side by side: shapes, icons, text placement match.
- Known gaps: icons use stroke-width 1 (Archi's 150 % export draws 1-device-px hairlines, so ours look
  slightly heavier at HiDPI); figures that position themselves from the text
  assume CENTER/TOP; Grouping type 1 tab ignores label width.
- 2026-12-22 (backlog 96, 125): Or junctions drawn as outlines (`web/src/notation/diagram.ts`), no resize
  handles on junctions. Backlog 101, 106: note and group border types, derived or stored line colour
  (`lineColour()` in the same file). Backlog 100: legends (`legend.md`). Second visual oracle `tests/build-fixture-notation-extras.ajs` (junctions, border
  types, line colours, legends) with `web/e2e/notation-extras.spec.ts`.

## 11. The Appearance tab: what Archi offers per object and stores (backlog 90e, 2026-12-22)

Oracle: `tests/build-fixture-appearance.ajs` sets every setting through jArchi and saves
`tests/fixtures/expected/appearance.archimate` (ZIP) plus Archi's render `appearance-view.png`;
`tests/probe-appearance.ajs` prints what Archi reads back. Beam: `crates/archimate-core/tests/appearance_oracle.rs`
(Archi's file saves byte for byte; Beam's `SetAppearance` commands on the same figures write the same file),
`web/e2e/appearance.spec.ts`, `web/unit/font.test.mjs`.

**Sections** (`com.archimatetool.editor/plugin.xml`, appearance tab, in this order; each shown only if the
object's UI provider `shouldExposeFeature(...)`, default true): Fill colour + Gradient (`FillColorSection`),
Fill opacity (`FillOpacitySection`, `alpha`), Line colour with "Derive from fill colour" + Line width
(`LineSection`), Line opacity + Line style (`LineSection2`), Icon colour (`IconColorSection`, element figures
only), Text alignment and position, Group / Note border type, connection sections, Border colour (image
objects), Font + Font colour (`FontSection`). Exceptions (`ui/factory/**/…UIProvider#shouldExposeFeature`):
Junction only fill colour, alpha, line colour (+derive), line width, line alpha; an image object only line
width, border colour, alpha, line alpha, line style; a view reference everything but the icon colour.

| Setting | Stored as | Default (= not stored) | Values / UI | Undo label |
|---|---|---|---|---|
| fill colour | attr `fillColor` | none | `#rrggbb` | Change Fill Colour |
| fill opacity | attr `alpha` | 255 | spinner 0–255, step 5 | Change Opacity |
| gradient | `<feature gradient>` | -1 | -1 None, 0 Top, 1 Left, 2 Right, 3 Bottom | Gradient |
| line colour | attr `lineColor` | none | used only with derive off | Line Colour |
| derive line colour | `<feature deriveElementLineColor>` | true | "false" stored | Derive line colour |
| line width | attr `lineWidth` | 1 | 1 Normal, 2 Medium, 3 Heavy | Line Width |
| line opacity | `<feature lineAlpha>` | 255 | 0–255 | Change Opacity |
| line style | `<feature lineStyle>` | the provider's: 1 dashed for Grouping, else 0 solid | 0 Solid, 1 Dashed `[8,4]`, 2 Dotted `[2,4]`, 3 None | Change Line Style |
| icon colour | `<feature iconColor>` | "" | `#rrggbb` | Icon Colour |
| font | attr `font` (SWT `FontData`) | none = default view font | see below | Change Font |
| font colour | attr `fontColor` | none (black) | `#rrggbb` | Change Font |
| text alignment | attr `textAlignment` | **2** (EMF default; a Group or Note stores 1 explicitly) | 1, 2, 4 | – |
| text position | attr `textPosition` | 0 (connections: 1 middle) | 0, 1, 2 | – |
| border colour | attr `borderColor` (image objects) | none = no border | `#rrggbb` | Change Border Colour |
| border type | attr `borderType` (Group, Note) | 0 | Group 0 Tabbed, 1 Rectangle; Note 0 Dog Ear, 1 Rectangle, 2 None | – |

- EMF does not write an attribute equal to its default; `FeatureCommand`/`FeaturesEList.putString` removes a
  feature set to its default. So "back to default" and "set to the default value" give the same file.
- **Attribute order** (EMF `eAllStructuralFeatures`, confirmed by the fixture): diagram object
  `id name targetConnections font fontColor lineWidth lineColor textAlignment fillColor alpha borderColor
  textPosition borderType imagePath imagePosition archimateElement model type`; connection
  `id name targetConnections font fontColor lineWidth lineColor textAlignment textPosition source target type
  archimateRelationship`. Features are written in the order they were first set (`FeaturesEList` appends).
  Beam's writer (`io.rs`, `emf_attribute_order`) sorts these attributes into that order.
- **Font strings** (Archi on Windows, `FontData(name, height, style).toString()`):
  `1|Arial|14.0|1|WINDOWS|1|0|0|0|0|700|0|0|0|1|0|0|0|0|Arial`: version 1, name, height in pt as a Java float,
  style bits (1 bold, 2 italic), platform, then LOGFONT (lfHeight 0, lfWeight 700 for bold, lfItalic 1, lfCharSet
  1, face name). Bold italic Segoe UI 9: `1|Segoe UI|9.0|3|WINDOWS|1|0|0|0|0|700|1|0|0|1|0|0|0|0|Segoe UI`. SWT
  reads `1|<name>|<height>|<style>|` on every platform (the platform part only on its own platform).
  `FontCompoundCommand` stores `null` when the chosen font equals the default view font, and the font dialog's
  colour as `fontColor` (black = null). Beam writes the Windows form (`web/src/font.ts`).
- **Rendering** (Archi's PNG vs Beam's screenshot match): the gradient fills only the main fill (darker faces
  keep the plain darker colour); `alpha` applies to fill and darker faces, `lineAlpha` to the outline; the type
  icon is drawn after `popState` at full alpha in the icon colour. A wider line stays inside the figure
  (`applyLineWidthOffset`); Beam insets the outline box by `(w-1)/2`. Line style NONE draws no outline. Group
  RECTANGLE is one rectangle (no tab); Note RECTANGLE a rectangle, NONE no outline. An image object is stretched
  to its bounds at the fill alpha, with an outline only when `borderColor` is set.

### Reset Image Aspect Ratio (`ED/diagram/actions/ResetAspectRatioAction.java`)
Context menu Position / alignment menu and toolbar; text "Reset Image Aspect Ratio". For each selected
image object with an image, or iconic figure with `imagePosition` FILL (9) and an image: skip locked objects
and bounds < 1; `current = h/(float)w`, `other` = image h/w (an image object: `getDefaultSize()` = the image
size); if `|other − current| > 0.01`: `w < h` → `w = (int)(h / other)`, else `h = (int)(w * other)`; one
`SetConstraintObjectCommand` ("Move/Resize") each, in an unlabelled compound. Beam: `Command::ResetAspectRatio`
(`edit/layout.rs`), undo label "Reset Image Aspect Ratio" (Archi's would read "Move/Resize" or nothing).
