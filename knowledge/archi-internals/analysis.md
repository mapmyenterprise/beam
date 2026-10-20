# Analysis: Navigator and model relations

Paths: `ED/` = `archi/com.archimatetool.editor/src/com/archimatetool/editor`.

## 1. Archi's Navigator view (`ED/views/navigator`)

A tree rooted at the selected concept (`NavigatorView` follows the selection unless **Pin to selection** is on).
Two radio buttons: **Down** ("Show target relations", the default) and **Up** ("Show source relations").

Children (`NavigatorViewer.NavigatorViewerContentProvider.getChildren`):

| Node | Down | Up |
|---|---|---|
| element | `getSourceRelationships()`: relationships it is the source of | `getTargetRelationships()`: relationships it is the target of |
| relationship | its own source relationships (relationships on the relationship), then its **target** | its own target relationships, then its **source** |
| anything else | none | none |

`hasChildren` = there are children; the tree expands lazily without end (cycles just repeat). Lists come in model
order (EMF keeps `sourceRelationships`/`targetRelationships` in the order the relationships were connected, which
on load is file order). Labels are the concept's name with its icon. Double-click opens properties; drag and drop
onto a view adds the concept.

## 2. Beam

- `crates/archimate-core/src/analysis.rs`: `navigator_children` follows the table above exactly;
  `neighbourhood` is Beam's own: breadth-first from one or more concepts, depth N1…Nk, direction out/in/both,
  only the given relationship types, excluded element types neither reached nor passed through, each concept
  once (cycles and self-loops end). Relationships can be reached as concepts (relationship to relationship).
- When the graph query language is chosen (backlog 23, user's decision), the depth panel's settings become a
  generated query over the same traversal.
- UI: the "Analysis" tab (`web/src/analysis.ts`). Tests: `crates/archimate-core/tests/analysis.rs`,
  `web/e2e/analysis.spec.ts`.
