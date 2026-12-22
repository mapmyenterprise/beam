# Archi's legend (Archi 5.10)

Reference: Archi `release_5.10.0`, paths relative to `sources/archi/`.
`MD = com.archimatetool.model/src/com/archimatetool/model`,
`ED = com.archimatetool.editor/src/com/archimatetool/editor`.
Built in Beam by backlog 100 (core `crates/archimate-core/src/legend.rs`, drawing `web/src/legend.ts`).

## 1. Model: a note with a feature

- A legend is an `IDiagramModelNote` (`xsi:type="archimate:Note"`) with the feature `legend`
  (`IDiagramModelNote.FEATURE_LEGEND`): `isLegend()` is "the feature exists"
  (`MD/impl/DiagramModelNote.java`). Older Archi versions see an ordinary note with no text.
- The feature value is the options string written by `LegendOptions#toFeatureString`
  (`MD/impl/LegendOptions.java`), always all five parts in this order:
  `display=15,rows=15,offset=0,color=1,sort=1`.

| part | meaning | default | range (setters clamp) |
|---|---|---|---|
| `display` | bit 1 elements, 2 relations, 4 specialization elements, 8 specialization relations | 15 | |
| `rows` | rows per column | 15 (`ROWS_PER_COLUMN_DEFAULT`) | 1..100 |
| `offset` | extra width per column | 0 | -200..200 |
| `color` | fill behind the type icons: 0 none, 1 core (Archi's default fill), 2 user (the user's default fill preference) | 1 | 0..2 |
| `sort` | 0 by name, 1 by category | 1 | 0..1 |

- Reading (`new LegendOptions(note)`) takes the first `key=` followed by an integer anywhere in the string
  (`FeatureOptions#parseInteger`, regex `key=\s*(-?\d+)\s*`); a missing part is the default.
- A legend made from the palette (`ED/diagram/ArchimateDiagramModelFactory`, property `LEGEND_MODEL_NAME`):
  name `Legend`, options from the preferences (`LegendPreferencePage`: rows 15, colours core, sort category;
  `PreferenceInitializer`), then the usual colours and gradient. jArchi:
  `view.createObject("diagram-model-legend", x, y, w, h)` writes the same (`textAlignment="1"`, name `Legend`,
  feature `display=15,rows=15,offset=0,color=1,sort=1`).
- Palette: "Legend" in the extras group after Note and Group (`ArchimateDiagramEditorPalette#createExtrasGroup`),
  default size **210 × 320** (`NoteUIProvider#getDefaultSize`).
- A legend hides the note's text, label expression, image, text alignment/position and border type
  (`NoteUIProvider.unsupportedLegendFeatures`); fill, line, font, alpha, gradient stay.

## 2. Contents: `ED/diagram/figures/diagram/LegendGraphics#update`

- Every `IDiagramModelArchimateComponent` in `note.getDiagramModel().eAllContents()`: all ArchiMate figures and
  connections of the view, nested ones and connections hidden by nesting included.
- Each counts as its **primary specialization** (`getPrimaryProfile()`, the first profile) if it has one,
  else as its EClass. Elements and relations are filtered by the four `display` bits.
- Label: an EClass shows the user's label preference `legendLabel_<EClass>` if set, else
  `ArchiLabelProvider.getDefaultName(eClass)` ("Business Actor", "Course of Action", "Access relation");
  a specialization shows its name.
- One row per distinct `ClassInfo(eObject, label, backgroundColor)` (a record in a `HashSet`).
- Order: relationships last (rank 50); with sort by category the elements rank strategy 0, business 1,
  application 2, technology 3 (Material too: it is a `TechnologyElement` and that is asked first), physical 4
  (Equipment, Facility, DistributionNetwork), motivation 5,
  implementation & migration 6, others 10 (Location, Grouping, Junction); then `Collator.getInstance()` on the
  label: spaces and hyphens do not count, so "Workflow" comes before "Work Package" (`tests/probe-legend-collator.ajs`).
  Sort by name puts all elements in rank 0.

## 3. Drawing: `LegendFigure` + `LegendGraphics#drawLegend`

- `LegendFigure` is a plain rectangle (`RectangleFigureDelegate`: fill colour, outline in the line colour,
  derived from the fill by default) with the rows painted on top, clipped to the bounds.
- Constants: `LEFT_MARGIN = 5`, `ICON_MARGIN = 26`, `VERTICAL_START = 5`, `VERTICAL_SPACING = 22`.
- Row `i`: `icon_x = x + 5`, `text_x = icon_x + 26`, `y = top + 5 + row × max(fontHeight, 22)`;
  `midY = y + max(fontHeight, 22) / 2`; text top at `y + max(0, (22 − fontHeight) / 2)` in the figure's font colour.
- Columns: every `rows` entries a new column starts at the top; it moves right by the previous column's widest
  text + 5 + 26, plus the `offset`.
- Icon: a specialization with an image draws the image (16 × 16) at `(icon_x + 4, midY − 8)`; everything else
  draws the type's `IIconDelegate` (the same vector glyph as the figure's corner icon; relations: the 13 × 13 glyph
  of `ED/diagram/figures/connections/*ConnectionFigure#getIconDelegate`) in black with the scheme's fill as
  background, at an origin per type (`LegendGraphics#drawIcon`, e.g. Business Actor `(icon_x + 8, midY − 8)`,
  all relations `(icon_x + 4, midY − 7)`).
- `getDefaultSize()` is the size the last drawing needed (Default Size fits the legend to its rows); without rows
  210 × 320.
- Live update (`LegendEditPart`): redrawn when an ArchiMate figure or connection is added to or removed from the view,
  when a concept on the view gets another specialization, and when the `legend` feature or the label / fill
  preferences change.

## 4. Inspector (`ED/propertysections/LegendSection`)

Concepts: Elements, Relationships; Specializations: Elements, Relationships (checkboxes); Sort: Name / Category;
Colour Scheme: None / Core / User; Rows per Column (spinner 1..100); Width Offset (spinner -200..200). Every change
writes the whole options string to every selected legend in one command (`FeatureCommand`, labels "Legend Elements",
"Legend Relations", "Legend Sort", "Legend Color", "Legend Rows", "Legend Offset").
