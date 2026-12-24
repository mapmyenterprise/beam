# Graph queries: the query language

Beam answers questions about a model with patterns: you draw with characters what you look for, and
Beam finds every place in the model that looks like it. The language is a **read-only subset of
openCypher**, the language of Neo4j and other graph databases, with the pattern syntax it shares with
the ISO standard GQL. A query never changes the model.

In the app, queries have their own tab: see "[The Query tab](#the-query-tab)".

Every example below runs in Beam's tests (`crates/archimate-core/tests/graph_query.rs`) on the small
model in "[The example model](#the-example-model)", and gives the result shown.

```cypher
MATCH (app:ApplicationComponent)-[:Serving]->(process:BusinessProcess)
RETURN app, process
```

```text
app      | process
Web Shop | Sell
```

## The Query tab

**Query**, below the canvas: write a query and press **Run** or Ctrl+Enter (Cmd+Enter on a Mac). **Help** has the
parts of a pattern and example queries to start from; one click puts them into the field. The last text is still
there after a reload.

- **A mistake** is shown with its line, marked in the text. If Beam knows the name you probably meant, one click
  changes it and runs the query again.
- **The table** has a column for each item of `RETURN`. A click on a concept selects it in the model tree, in
  Properties and on the open view; a click on a view opens it. A click on a column's name sorts the table, for
  looking only: the order of the query comes back with the third click.
- **Select on View** selects all concepts of the result on the open view. **Show in Visualiser** draws its elements
  and the relationships between them; a relationship brings its two ends along.
- **Copy** and **Export CSV…** take the table as it is shown. The file has the delimiter and encoding of the CSV
  export used last. Texts that a spreadsheet would run as a formula are made harmless, as with the option "Excel
  compatible" of the CSV export: `=1+1` gets a space in front, `0123` is written as `="0123"`.
- **Save…** keeps the query under a name in this browser, not in the model file.
- **After a change to the model** the result stays, marked as possibly out of date, with **Run again**. Beam never
  runs a query by itself.
- **From the analysis:** "Edit as Query" in the Analysis tab writes the depth analysis as a query, to change it and
  see it as a table.

A query changes nothing, so viewers of a shared model can use the tab, too.

### In scripts

`beam.query("…")` gives the rows to a jArchi script in Beam. It is Beam's own; Archi does not know it. Each row is
an object with the columns as keys. Concepts and views are the objects of the jArchi API, so a script can read and
change them; a path is `{ nodes, relationships }`, an `IN_VIEW` step `{ concept, view }`.

```js
beam.query('MATCH (a:ApplicationComponent) WHERE NOT (a)--() RETURN a, a.prop["Owner"] AS owner').forEach(function (row) {
  console.log(row.a.name, row.owner);
});
```

A script does not stop the page, so it may do 20 times the work of the tab and is not limited to 10,000 rows.

## The model as a graph

| In the model | In a query |
|---|---|
| Element | a node: `(n)` |
| Relationship | a step between two nodes: `-[r]->`. **Also a node itself:** `(r)`, because ArchiMate relationships can start and end at relationships |
| View | a node with the label `View` |
| Concept shown on a view | a step from the concept to the view: `(e)-[:IN_VIEW]->(v:View)`, one per view, however many figures show it. A relationship is on a view if a connection shows it |
| Folders, notes, groups, sketch and canvas views | not in the graph |

## Patterns

**Nodes** are in round brackets: `(name:Label {property: value})`. Each part can be left out.
`()` is any node: element, relationship or view.

Labels are case-sensitive. A node has these:

| Label | Nodes |
|---|---|
| `BusinessActor`, `ApplicationComponent`, `Node`, `Junction` … | elements of this type, named as in Archi's files |
| `StrategyLayer`, `BusinessLayer`, `ApplicationLayer`, `TechnologyLayer`, `PhysicalLayer`, `MotivationLayer`, `ImplementationLayer` | elements of the layer, as Archi's folders have them. `TechnologyLayer` includes the physical elements. Grouping, Location and Junction have no layer |
| `Element` | all elements |
| `ServingRelationship` or `Serving`, … | relationships of this type |
| `Relationship` | all relationships |
| `View` | all views |

`|` means "or":

```cypher
MATCH (n:BusinessProcess|Goal) RETURN n.name, n.type
```

```text
n.name        | n.type
Sell          | BusinessProcess
Ship          | BusinessProcess
Fast delivery | Goal
```

**Steps** go along relationships. The arrow is the direction from the relationship's source to its
target:

| Step | Follows |
|---|---|
| `-[r:Serving]->` | a Serving relationship that starts at the left node |
| `<-[r:Serving]-` | one that starts at the right node |
| `-[r:Serving]-` | either |
| `-[:Serving\|Flow]->` | one of these types, with or without `Relationship` at the end |
| `-[]->`, `-->`, `<--`, `--` | any ArchiMate relationship, **not** `IN_VIEW`: that step has to be named |
| `-[:Serving\|IN_VIEW]-` | both kinds |

Several patterns are separated by commas; where they use the same name, it is the same node:

```cypher
MATCH (server:Node)-->(app)-[:Flow]->(other), (other)-->(service:ApplicationService)
RETURN server, app, other, service
```

```text
server | app      | other        | service
Server | Web Shop | Order System | Order Service
```

A relationship as a node: what is attached to the flow?

```cypher
MATCH (a)-[flow:Flow]->(b), (flow)--(note)
RETURN a, flow.name, b, note
```

```text
a        | flow.name | b            | note
Web Shop | orders    | Order System | Fast delivery
```

Within one `MATCH` no relationship is used twice, as in openCypher; a node can be. So no path goes back
over the relationship it came by.

### Repeated steps

A step can be repeated. Both ways to write it mean the same:

| openCypher | GQL | Length |
|---|---|---|
| `-[:Serving*1..5]->` | `-[:Serving]->{1,5}` | 1 to 5 relationships |
| `-[:Serving*3]->` | `-[:Serving]->{3}` | exactly 3 |
| `-[:Serving*..5]->` (from 1) | `-[:Serving]->{,5}` (**from 0**) | up to 5 |
| `-[:Serving*]->` | `-[:Serving]->+` | 1 or more |
| `-[:Serving*0..]->` | `-[:Serving]->*` | 0 or more (0: the two nodes are the same one) |

Every path counts, so a node that can be reached in two ways gives two rows. The name of a repeated
step stands for the **list** of its relationships.

```cypher
MATCH (n:Node)-[steps]->{1,3}(p:BusinessProcess)
RETURN n, size(steps) AS steps, p
```

```text
n      | steps | p
Server | 2     | Sell
Server | 3     | Ship
```

Paths multiply quickly in a connected model. To find what can be reached, ask for shortest paths:
that gives each node once and stays fast.

### Paths and shortest paths

`p = …` gives the whole path a name, for `length(p)`, `nodes(p)` and `relationships(p)`.

```cypher
MATCH p = shortestPath((c:BusinessActor)-[*]-(s:Node))
RETURN p, length(p)
```

```text
p                                   | length(p)
Customer – Sell – Web Shop – Server | 3
```

| openCypher | GQL | |
|---|---|---|
| `shortestPath((a)-[*..6]-(b))` | `ANY SHORTEST (a)-[]-{1,6}(b)` | one shortest path for each pair of nodes; of several the first in model order |
| `allShortestPaths((a)-[*]-(b))` | `ALL SHORTEST (a)-[]-+(b)` | all shortest paths for each pair |

The path has exactly one step, whose smallest length is 0 or 1. From a node to itself there is only the
path of length 0. What `WHERE` says about the path is checked after the shortest path was found.

## Properties

| Property | |
|---|---|
| `n.name`, `n.documentation` | text; **an empty one is `null`**, because Archi does not distinguish empty from missing |
| `n.type` | the ArchiMate type, `BusinessActor` or `ServingRelationship`; `View` for a view |
| `n.id` | the id in the model file |
| `n.specialization` | the name of the specialization, or `null` |
| `n.prop["Owner"]` | the value of the user property `Owner`, or `null` if there is none. **If the key is there several times, the first value** in Archi's order. A property without a value is the empty text |
| `n.props["Owner"]` | the list of all its values; `[]` if there is none |

Any other name after the dot is an error, so that a typing mistake does not look like a missing value.

**All values of user properties are texts.** `toInteger` and `toFloat` make numbers of them:

```cypher
MATCH (n:ApplicationComponent)
WHERE toInteger(n.prop["Cost"]) > 2000 OR "Sales" IN n.props["Owner"]
RETURN n, n.prop["Owner"], n.props["Owner"] AS owners
```

```text
n            | n.prop["Owner"] | owners
Web Shop     | Sales           | [Sales]
Order System | IT              | [IT, Sales]
```

Comparing a text with a number is an error if Beam can see it in the query.

## Conditions

| | |
|---|---|
| Compare | `=`, `<>`, `<`, `<=`, `>`, `>=` (numbers, texts by character code, booleans) |
| Combine | `AND`, `OR`, `XOR`, `NOT` |
| Missing | `IS NULL`, `IS NOT NULL` |
| In a list | `n.name IN ["Sell", "Ship"]` |
| Texts | `STARTS WITH`, `ENDS WITH`, `CONTAINS`, all case-sensitive (use `toLower`) |
| Regular expression | `n.name =~ "(?i)web.*"`; it has to match the whole text. No look-around and no back references |
| Label | `n:ApplicationLayer`, `r:Serving` |
| Pattern | `(n)-[:Serving]->()`: is there one? It cannot introduce names |
| Pattern with condition | `EXISTS { (n)-->(m) WHERE m.name = "Sell" }` |

`{name: "Sell"}` in a node or step is short for `WHERE … = …`. It takes the built-in properties; the
values can only use names of earlier clauses.

Which applications are connected with nothing?

```cypher
MATCH (app:ApplicationComponent)
WHERE NOT (app)--()
RETURN app
```

```text
app
Fax Gateway
```

**`null` is "unknown".** A comparison with it is neither true nor false but `null`, `NOT null` is `null`,
and `WHERE` only keeps what is true. So `n.prop["Owner"] <> "IT"` does not find components without an
owner:

```cypher
MATCH (app:ApplicationComponent)
WHERE app.prop["Owner"] <> "IT" OR app.prop["Owner"] IS NULL
RETURN app, app.prop["Owner"] AS owner
```

```text
app         | owner
Web Shop    | Sales
Fax Gateway | null
```

## Clauses

A query is a chain of clauses and ends with `RETURN`:

| Clause | |
|---|---|
| `MATCH pattern, … WHERE condition` | finds places in the model; a second `MATCH` goes on from each |
| `OPTIONAL MATCH pattern WHERE condition` | the same, but where nothing is found, the row stays and the new names are `null` |
| `WITH items … WHERE condition` | makes the rows for the next clause; only what is listed can be used after it |
| `RETURN items` | the columns of the result |

`WITH` and `RETURN` take: `DISTINCT`, `*` (all names), `AS name` (needed in `WITH`, except for names),
then `ORDER BY … DESC`, `SKIP n` (or `OFFSET n`) and `LIMIT n`.

```cypher
MATCH (e:ApplicationLayer)
OPTIONAL MATCH (e)-[:IN_VIEW]->(v:View)
RETURN e, collect(v.name) AS views
```

```text
e             | views
Web Shop      | [Applications, Processes]
Order System  | [Applications]
Fax Gateway   | []
Order Service | [Processes]
```

### Counting

`count(*)`, `count(x)`, `collect(x)`, `min(x)`, `max(x)`, `sum(x)` and `avg(x)` work over groups of rows,
also with `DISTINCT` inside: `count(DISTINCT x)`. The items without such a function make the groups. `null`
is not counted. `count` of no rows is 0, and `min`, `max` and `avg` are `null`.

Which elements have more than two relationships?

```cypher
MATCH (e:Element)-[r]-()
WITH e, count(r) AS n
WHERE n > 2
RETURN e, n ORDER BY n DESC, e.name
```

```text
e            | n
Order System | 3
Web Shop     | 3
```

What does it cost per owner?

```cypher
MATCH (app:ApplicationComponent)
RETURN app.prop["Owner"] AS owner, sum(toInteger(app.prop["Cost"])) AS cost
ORDER BY cost DESC
```

```text
owner | cost
IT    | 5000
Sales | 1200
null  | 0
```

### Order

Without `ORDER BY` the rows are in **model order**, the order of the model tree's folders: by the first
node of the pattern as you wrote it, then by the first relationship, and so on through the pattern. A
path comes before the longer paths that go on from it. The same query always gives the same rows in the
same order.

`ORDER BY` keeps that order among equal rows. It sorts numbers before `null`, texts before numbers, texts by
character code (capital letters first), and nodes in model order. `null` comes last, with `DESC` first.

## Functions

| Function | |
|---|---|
| `type(n)`, `id(n)` | as `n.type`, `n.id`; `type` of an `IN_VIEW` step is `IN_VIEW` |
| `labels(n)` | list of the labels: type, layer, `Element` or `Relationship` |
| `startNode(r)`, `endNode(r)` | source and target of a relationship |
| `length(p)`, `nodes(p)`, `relationships(p)` | of a path |
| `size(x)` | entries of a list, characters of a text |
| `coalesce(a, b, …)` | the first that is not `null` |
| `toLower(t)`, `toUpper(t)` | |
| `toInteger(x)`, `toFloat(x)`, `toString(x)` | `null` if it is no number |

Names of functions and keywords can be written in capital or small letters. `+` adds numbers and joins texts and
lists; `-`, `*`, `/` and `%` calculate (whole numbers divide to whole numbers). `list[0]` is the first entry
of a list, `list[-1]` the last.

Texts are in `"` or `'`, with `\\`, `\"`, `\'`, `\n`, `\t` and `\u00e4` (ä) for special characters. Names with spaces
are in backticks: `` `my name` ``. `//` starts a comment to the end of the line, `/* … */` encloses one.

## Limits

A query can neither hang Beam nor fill the memory:

| Limit | Default | When it is reached |
|---|---|---|
| Rows in the result | 10,000 | the first rows are there, and the result says that it was cut |
| Work (nodes and relationships looked at, conditions checked) | 10,000,000 steps, about a second in the browser | error; there is no partial result, because it could be wrong |
| Values kept for sorting, grouping and the result | 2,000,000 | error |
| Length of the query | 256 KB | error |
| Clauses, nodes and steps in a query; items in a `RETURN` | 100 each | error |
| Brackets and operators inside each other | 64 levels | error |

If a query takes too much: give every node a label, keep repeated steps short, ask for shortest paths instead of
all paths.

## Different from openCypher

- **No writing:** `CREATE`, `SET`, `DELETE`, `MERGE` and the like are refused.
- **Not there** (each gives an error that says so): `UNION`, `UNWIND`, `CALL`, subqueries except `EXISTS { … }`,
  parameters (`$name`), `CASE`, maps as values, list comprehensions and `any`/`all`/`none`, parts of lists
  (`list[1..3]`), chained comparisons (`1 < x < 5`), powers, labels combined with `&` or `!`, repeated parts of
  paths longer than one step, `WHERE` inside a node, other functions.
- **Relationships are nodes too**, so `()` and `(n)` also match relationships and views. Use `(n:Element)`.
- **Stricter:** unknown labels, types and property names are errors, not empty results. So are comparisons
  between types that can never be equal, like a text with a number.
- **More lenient:** calculations never fail. Division by zero, a whole number that gets too large, or a function
  on the wrong kind of value gives `null`; openCypher ends the query with an error for most of these.
- `ORDER BY` and results without it have a fixed order; openCypher leaves it open.
- `type(n)` also works for elements, and gives `ServingRelationship`, not `Serving`.
- The relationships of a shortest path are not compared with those in the rest of the `MATCH`; and the path
  from a node to itself exists only with length 0.

## The example model

- Business: actor **Customer**, processes **Sell** and **Ship**
- Application: components **Web Shop** (Owner: Sales, Cost: 1200), **Order System** (Owner: IT, Owner: Sales,
  Cost: 5000) and **Fax Gateway**, service **Order Service**
- Technology: node **Server**
- Motivation: goal **Fast delivery**
- Relationships: Customer is assigned to Sell; Web Shop serves Sell; a flow named "orders" goes from Web Shop to
  Order System; Order System realizes Order Service, which serves Ship; Server serves Web Shop and Order System;
  Fast delivery is associated with the flow
- Views: **Applications** shows Web Shop, Order System and the flow; **Processes** shows Sell, Ship, Order Service
  and Web Shop
