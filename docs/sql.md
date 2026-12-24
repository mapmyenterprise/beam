# SQL over the model

Beam shows a model as tables and answers questions about them in SQL. The tables are the ones of the CSV and Excel
export, so what you already do with Archi's CSV files works here without exporting first. A query only reads: it
never changes the model.

For questions about how things are connected over several steps, [graph queries](query-language.md) are shorter. SQL
is better at counting, comparing, and turning properties into columns.

Every example below runs in Beam's tests (`web/unit/sql.test.mjs`) on the model of **Load sample** and gives the
result shown.

```sql
SELECT type, name, folder FROM elements WHERE type LIKE 'Application%' ORDER BY name
```

```text
type                 | name          | folder
ApplicationService   | Order Service | Application
ApplicationComponent | Shop App      | Application
```

## In the Query tab

**Query**, below the canvas: choose **SQL** in the list on the left, write a query and press **Run** or Ctrl+Enter
(Cmd+Enter on a Mac). **Help** lists the tables with their columns, and examples; a click puts a name or an example
into the query.

- **The first query** of a model loads SQL and fills the tables, which takes a moment for a large model. After a
  change to the model the tables are filled again for the next query. All of this happens in your browser; nothing is
  sent to a server.
- **Stop** ends a query that takes too long.
- **An id in the result is a link**: to the element or relationship in the model tree, in Properties and on the open
  view, or to the view it belongs to. So select `id` along with the name. **Select on View** and **Show in
  Visualiser** take all elements and relationships whose ids are in the result.
- **A mistake** is shown with its place, if the engine tells it. If Beam knows the table or column you probably
  meant, one click changes it and runs the query again.
- Sorting by a click, **Copy**, **Export CSV…**, **Export Excel…**, **Save…** and the mark on a result that may be out
  of date work as for [graph queries](query-language.md#the-query-tab). SQL and graph patterns each have their own
  text and saved queries.

## The tables

| Table | One row for | Columns |
|---|---|---|
| `elements` | each element. **The first row is the model itself**, with the type `ArchimateModel` and its purpose as the documentation | `id`, `type`, `name`, `documentation`, `specialization`, `folder`, `views` |
| `relations` | each relationship | `id`, `type`, `name`, `documentation`, `source`, `target`, `specialization`, `source_name`, `source_type`, `target_name`, `target_type`, `access_type`, `directed`, `strength`, `folder`, `views` |
| `properties` | each property of the model, an element, a relationship, a view or a folder | `id`, `key`, `value`, `owner_type`, `owner_name` |
| `views` | each view, also sketches and canvases | `id`, `type`, `name`, `documentation`, `viewpoint`, `folder` |
| `view_objects` | each figure on a view: elements, groups, notes, references to views | `view`, `id`, `type`, `name`, `element`, `element_type`, `referenced_view`, `parent`, `x`, `y`, `width`, `height` |
| `view_connections` | each connection on a view | `view`, `id`, `type`, `name`, `relationship`, `relationship_type`, `source`, `target` |
| `folders` | each folder | `id`, `name`, `type`, `parent`, `path`, `documentation` |

The names are those of the export in small letters, with `_` for a space: "Source Name" is `source_name`. Capitals do
not matter: `SELECT Name FROM Elements` works, too.

- **Ids connect the tables.** `relations.source` and `relations.target` are ids of elements (or of relationships),
  `properties.id` is the id of the owner, `view_objects.element` the element a figure shows, `view_objects.view` and
  `view_connections.view` the view, `view_connections.relationship` the relationship. `view_connections.source` and
  `target` are ids of figures.
- **Types** are Archi's names: `ApplicationComponent`, `ServingRelationship`.
- **`folder`** is the path, such as `Application/Core systems`; `folders.path` is the same path.
- **`views`** in `elements` and `relations` is the number of views that show the concept.
- **An empty field is `NULL`**: write `documentation IS NULL`, not `documentation = ''`.
- **Everything else is text**, property values as well. Only `views`, `x`, `y`, `width` and `height` are numbers. To
  compare or add up a property, make a number of it: `CAST(value AS REAL)`.
- `properties` also has Archi's special rows for relationships and junctions, as the CSV export does: `Access_Type`,
  `Influence_Strength`, `Directed`, `Junction_Type`.

## Examples

How many elements of each type? The model's own row is left out:

```sql
SELECT type, count(*) AS elements
FROM elements
WHERE type <> 'ArchimateModel'
GROUP BY type
ORDER BY elements DESC, type
LIMIT 5
```

```text
type                 | elements
ApplicationComponent | 1
ApplicationService   | 1
BusinessActor        | 1
BusinessObject       | 1
BusinessProcess      | 1
```

What is related to what? `relations` already has the names and types of both ends:

```sql
SELECT source_name, type, target_name
FROM relations
WHERE source_type LIKE 'Business%'
ORDER BY source_name, type
```

```text
source_name | type                   | target_name
Buyer       | AssignmentRelationship | Place Order
Customer    | AssignmentRelationship | Buyer
Place Order | AccessRelationship     | Order
Place Order | TriggeringRelationship | null
```

Elements without documentation, per folder:

```sql
SELECT folder, count(*) AS elements, count(*) - count(documentation) AS undocumented
FROM elements
WHERE type <> 'ArchimateModel'
GROUP BY folder
ORDER BY undocumented DESC, folder
LIMIT 3
```

```text
folder                | elements | undocumented
Application           | 3        | 3
Business              | 4        | 3
Technology & Physical | 2        | 2
```

**Properties as columns**, one row for each element:

```sql
SELECT e.name,
  max(CASE WHEN p.key = 'owner' THEN p.value END) AS owner,
  max(CASE WHEN p.key = 'cost' THEN CAST(p.value AS REAL) END) AS cost
FROM elements e
LEFT JOIN properties p ON p.id = e.id
WHERE e.type IN ('ApplicationComponent', 'ApplicationService')
GROUP BY e.id, e.name
ORDER BY e.name
```

```text
name          | owner  | cost
Order Service | null   | null
Shop App      | Team A | 1000
```

Which views show an element?

```sql
SELECT DISTINCT e.name AS element, v.name AS view
FROM elements e
JOIN view_objects o ON o.element = e.id
JOIN views v ON v.id = o.view
WHERE e.name LIKE '%shop%' OR e.name = 'Buyer'
ORDER BY e.name, v.name
```

```text
element  | view
Buyer    | Main View
Shop App | Main View
```

The size of each view, with how many elements it shows and how many figures it has:

```sql
SELECT v.name, count(DISTINCT o.element) AS elements, count(o.id) AS figures
FROM views v
LEFT JOIN view_objects o ON o.view = v.id
GROUP BY v.id, v.name
ORDER BY elements DESC
```

```text
name        | elements | figures
Main View   | 9        | 11
Second View | 2        | 2
```

Elements that no relationship starts or ends at:

```sql
SELECT type, name
FROM elements e
WHERE type <> 'ArchimateModel'
  AND NOT EXISTS (SELECT 1 FROM relations r WHERE r.source = e.id)
  AND NOT EXISTS (SELECT 1 FROM relations r WHERE r.target = e.id)
```

```text
type        | name
WorkPackage | Shop Rollout
```

What figures stand inside another figure?

```sql
SELECT outside.name AS outside, inside.name AS inside, inside.x, inside.y
FROM view_objects inside
JOIN view_objects outside ON outside.id = inside.parent
ORDER BY inside.x
```

```text
outside    | inside   | x   | y
App Server | Shop App | 60  | 340
App Server | Runtime  | 260 | 340
```

Everything that can be reached from an element, with the number of steps. `UNION` instead of `UNION ALL` leaves out
rows that are there already, and the limit on `steps` ends a circle:

```sql
WITH RECURSIVE reached(id, steps) AS (
  SELECT id, 0 FROM elements WHERE name = 'Customer'
  UNION
  SELECT r.target, steps + 1 FROM reached JOIN relations r ON r.source = reached.id WHERE steps < 5
)
SELECT e.name, e.type, min(steps) AS steps
FROM reached JOIN elements e ON e.id = reached.id
GROUP BY e.id
ORDER BY steps, e.name
```

```text
name        | type            | steps
Customer    | BusinessActor   | 0
Buyer       | BusinessRole    | 1
Place Order | BusinessProcess | 2
null        | Junction        | 3
Order       | BusinessObject  | 3
```

The two most connected elements of each layer's folder, with a window function:

```sql
WITH counted AS (
  SELECT e.folder, e.name, count(r.id) AS relations
  FROM elements e JOIN relations r ON e.id IN (r.source, r.target)
  GROUP BY e.id
)
SELECT folder, name, relations
FROM (SELECT *, row_number() OVER (PARTITION BY folder ORDER BY relations DESC, name) AS place FROM counted)
WHERE place <= 2 AND folder IN ('Business', 'Application')
ORDER BY folder, place
```

```text
folder      | name          | relations
Application | Order Service | 2
Application | Order Record  | 1
Business    | Place Order   | 4
Business    | Buyer         | 2
```

## The SQL

The engine is [SQLite](https://sqlite.org/lang.html), so everything its `SELECT` knows is there: joins, `WITH`
(also recursive), window functions, and its functions for texts, numbers and dates.

- **Texts are in single quotes**, names with special characters in double quotes. `"Goal"` is a column, `'Goal'` a text.
- **`LIKE` ignores capitals, but only of the letters A to Z**, and so do `lower()` and `upper()`: `'%über%'` does not
  find "Übersicht". `ORDER BY` sorts by character codes, so "Ä" comes after "Z" and "a" after "Z";
  `ORDER BY name COLLATE NOCASE` ignores capitals. A click on a column's name sorts as your language does.
- **`group_concat(name, ', ')`** puts the texts of a group into one cell.

### Limits

| | |
|---|---|
| Statements | one, and only reading: `SELECT`, `WITH`, `VALUES`, `EXPLAIN QUERY PLAN` |
| Rows of a result | 10,000, and one million cells or 20 million characters in all; a longer result is cut and says so |
| Columns of a result | 200 |
| One value | 10 MB |
| Memory | 768 MB, the tables included |
| Time | none: use **Stop** |

A query cannot read files, reach the network or see anything but the tables of the open model.
