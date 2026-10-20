# Visualiser (Archi's Zest view) and Generate View

Paths: `Z/` = `archi/com.archimatetool.zest/src/com/archimatetool/zest`,
`ED/` = `archi/com.archimatetool.editor/src/com/archimatetool/editor`.

## 1. Archi's Visualiser (`Z/ZestView.java`, `ZestViewerContentProvider.java`)

A graph (Eclipse Zest, `SpringLayoutAlgorithm`) around the concept selected anywhere in the
workbench. It follows the selection unless **Pin** is on (`selectionChanged`).

**Menu settings**, all stored as preferences (`IPreferenceConstants`):

| Setting | Values | Default (`PreferenceInitializer`) |
|---|---|---|
| Depth | radio items "Depth 1" … "Depth 6"; stored as 0 … 5 (`createDepthAction(i, i + 1)`) | 0 = "Depth 1" |
| Viewpoint Filter | "None" + every viewpoint | none |
| Element Filter | "All" or element types, by layer (Strategy, Business, Application, Technology, Physical, Motivation, Implementation and Migration, Other) | all |
| Relationship Filter | "All" or relationship types | all |
| Direction | Both / Incoming / Outgoing | Both |
| Manhattan Router | on/off | off |

**Content** (`getElements`): a relationship as input shows just that relationship (its two ends).
An element as input: `getRelations(mainList, checkList, concept, 0)`:

```
if checkList contains concept: return;  checkList.add(concept)
if count > depth: return;  count++
for each relationship of concept (source or target side):
    other = the other end; direction = OUT if concept is the source, else IN
    if !mainList.contains(rel) && viewpoint allows other && relationship type visible
       && direction matches (or Both) && other is an element && element type visible:
        mainList.add(rel)
    if viewpoint allows other && relationship type visible && direction matches:
        getRelations(mainList, checkList, other, count)     // also through filtered element types
```

The nodes are the ends of the relationships in `mainList`. Consequences:

- **Element filter hides, but does not cut**: a filtered element type is not added, but the walk
  goes on through it. The viewpoint filter does cut (neither shown nor walked).
- **Depth-first with one visited set**: a concept first reached on a long path at the depth limit
  is marked visited and not expanded when it is later reached on a shorter path. What is shown can
  depend on the order of `getAllRelationshipsForConcept` (and `mainList` is a `HashSet`).
- Relationships whose other end is a relationship are never added (nodes are elements only).
- A relationship from a filtered (hidden) concept to a visible element is added, which brings the
  hidden concept back as an edge end (Zest draws both ends of an edge).

**Drill down** (`Z/DrillDownManager.java`): double-click = "Go Into" (the node becomes the input,
the previous one goes on a back stack); "Go Back"; "Go Home" (the concept the view started from).
Node positions are kept per input concept while drilling. Other actions: Layout (run again), Export
As Image, Copy As Image, Select in Model Tree, Properties.

## 2. Archi's Generate View (`ED/tools/GenerateViewCommand.java`)

Tree/diagram action for selected elements. Dialog: view name (default "Generated View for " + the
first element's name), viewpoint, "Add all available connections". The view goes into the
default Views folder; it adds the selected elements (x = 20, y += 100) and every element directly
connected to them (`getElementsToAdd`, only types the viewpoint allows), in columns from x = 170
(y += 80, new column after y > 700), all with default size (bounds width/height -1). Connections:
for each object in order, for each of its element's **source relationships** (model order), a
connection to each object showing the target; without "add all", only connections touching a
selected element. Then connections to connections. One command ("Generate View").

## 3. Beam (`crates/archimate-core/src/visualiser.rs`, `web/src/visualiser.ts`)

- Same settings as Archi plus: **any depth** (or none), a whole-model mode, text (name,
  documentation, property values), property key/value and specialization filters, user-hidden
  nodes, pinned positions, and three layouts (force-directed, by layer, radial by depth).
- **Depth is the shortest distance** (breadth-first), not Archi's depth-first quirk: the result
  does not depend on hash or list order. Outgoing relationships are taken before incoming ones,
  each in model order.
- The **type/text/property/specialization filters hide but walk through** by default, like
  Archi's element filter ("Walk through hidden elements", can be switched off). The viewpoint and
  user-hidden nodes cut, like Archi's viewpoint filter. The start element always shows. Only
  relationships between two shown elements are drawn (Beam leaves out Archi's "hidden end comes
  back" case).
- Nodes are elements; relationships between them are edges (as Archi).
- The graph is drawn as a view (a `Diagram` that is not in the model), so it uses the normal
  renderer and **Generate View** stores exactly the picture: object order = node order (start,
  then by depth), connections in Archi's Generate View order (per object, source relationships in
  model order), explicit default sizes, one undo step "Generate View", default name
  "Generated View for {name}". Archi loads such a file and reports the same bounds (probe
  `tests/probe-generated-view.ajs` on the dump of `tests/visualiser.rs`, `VISUALISER_DUMP=<dir>`).
- Layouts are deterministic: force-directed starts from the radial layout; the layered layout puts
  each layer in rows (Motivation, Strategy, Business, Application, Technology, Implementation &
  Migration, Other; a Junction stays in Other, its Archi folder) and orders a row by connected
  groups laid out from one end (Cuthill–McKee), so a chain inside a layer never has a line through
  a figure. Pinned nodes keep their place in every layout.
- **Size and time.** Building the graph is linear (cheap even for big models). Layout and
  drawing are not: the first version compared every node with every other (force layout and
  overlap removal) and froze the browser on a big whole-model graph. Now both look only at
  nodes in neighbouring grid cells, and the force layout and overlap removal run on a fixed
  *work* budget (node pairs counted, not time measured, so the result stays deterministic).
  Measured: core about 0.5 s for 3,200 elements (native release); in Chromium about 1 s for
  800 elements and 3 s for 3,200, mostly drawing the SVG. A **size limit** (Settings ▸
  Visualiser, default 1,000 elements and 3,000 relationships; `max_nodes`/`max_edges` in the
  query) stops before layout: the result only carries the size (`too_large`), and the tab offers
  "Reset Visualiser", "Change Limits…" and "Draw Anyway" (for exactly that graph).
- Tests: `crates/archimate-core/tests/visualiser.rs` (with a synthetic model of any size and an
  ignored `timing` test: `cargo test --release --test visualiser timing -- --ignored --nocapture`),
  `web/e2e/visualiser.spec.ts`.
