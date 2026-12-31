// The graph query panel's logic without a page (story 23.2): where an error is, what a cell says as
// text, sorting, the concepts of a result, and the query that finds what the depth analysis finds
// (27); the same for results of SQL (28), whose cells are texts, numbers and ids. No DOM and no
// imports at run time, so that it is tested in Node (unit/query-text.test.mjs).

import type { GraphCell } from "./generated/GraphCell";
import type { GraphQueryError } from "./generated/GraphQueryError";

/** Where the full reference of the language is. */
export const REFERENCE_URL = "https://github.com/mapmyenterprise/beam-ea/blob/main/docs/query-language.md";

/** The example queries of the help; their titles are in query-panel.ts, where they are translated. */
export const EXAMPLES = {
  type: `MATCH (a:ApplicationComponent)
RETURN a, a.documentation AS documentation`,
  unserved: `MATCH (a:ApplicationComponent)
WHERE NOT (a)-[:Serving|Realization]->()
RETURN a`,
  hidden: `MATCH (e:Element)
WHERE NOT (e)-[:IN_VIEW]->(:View)
RETURN e, e.type AS type ORDER BY type`,
  views: `MATCH (e:BusinessLayer)
OPTIONAL MATCH (e)-[:IN_VIEW]->(v:View)
RETURN e, collect(v) AS views`,
  connected: `MATCH (e:Element)-[r]-()
RETURN e, count(r) AS relationships
ORDER BY relationships DESC LIMIT 20`,
  property: `MATCH (e:Element)
WHERE e.prop["Owner"] IS NOT NULL
RETURN e.prop["Owner"] AS owner, count(e) AS elements
ORDER BY elements DESC`,
  path: `MATCH p = shortestPath((a:BusinessActor)-[*]-(b:ApplicationLayer))
RETURN a, b, length(p) AS steps, p`,
};

/** The reference of SQL (story 28) and its examples; the titles are in query-panel.ts, too. */
export const SQL_REFERENCE_URL = "https://github.com/mapmyenterprise/beam-ea/blob/main/docs/sql.md";

/** The SQL name of a column of the table export: "Source Name" is `source_name`. */
export const sqlName = (column: string) => column.toLowerCase().replace(/ /g, "_");

export const SQL_EXAMPLES = {
  types: `SELECT type, count(*) AS elements
FROM elements
WHERE type <> 'ArchimateModel'
GROUP BY type
ORDER BY elements DESC`,
  relations: `SELECT source_type, type, target_type, count(*) AS relations
FROM relations
GROUP BY source_type, type, target_type
ORDER BY relations DESC`,
  hidden: `SELECT id, type, name, folder
FROM elements
WHERE views = 0
ORDER BY type, name`,
  properties: `SELECT e.id, e.name,
  max(CASE WHEN p.key = 'Owner' THEN p.value END) AS owner,
  max(CASE WHEN p.key = 'Status' THEN p.value END) AS status
FROM elements e
LEFT JOIN properties p ON p.id = e.id
WHERE e.type = 'ApplicationComponent'
GROUP BY e.id, e.name
ORDER BY e.name`,
  doubles: `SELECT type, lower(trim(name)) AS same_name, count(*) AS elements, group_concat(id, ' ') AS ids
FROM elements
GROUP BY type, same_name
HAVING count(*) > 1
ORDER BY elements DESC`,
  views: `SELECT v.id, v.name, count(DISTINCT o.element) AS elements, count(o.id) AS figures
FROM views v
LEFT JOIN view_objects o ON o.view = v.id
GROUP BY v.id, v.name
ORDER BY elements DESC`,
};

// ── errors ──

/** Longest part of a line shown before and after the mark. */
const CONTEXT = 60;

export interface ErrorPlace {
  /** From 1; columns count UTF-16 units, as editors do. */
  line: number;
  column: number;
  /** The line of the error in three parts; long lines are cut with "…". */
  before: string;
  /** Empty: the place between `before` and `after`, such as the end of the query. */
  marked: string;
  after: string;
}

export function errorPlace(query: string, offset: number, length: number): ErrorPlace {
  const start = Math.min(offset, query.length);
  const from = start === 0 ? 0 : query.lastIndexOf("\n", start - 1) + 1;
  const next = query.indexOf("\n", start);
  const to = next < 0 ? query.length : next;
  const end = Math.min(start + length, to);
  const before = query.slice(from, start);
  const after = query.slice(end, to);
  return {
    line: query.slice(0, start).split("\n").length,
    column: start - from + 1,
    before: before.length > CONTEXT ? "…" + before.slice(-CONTEXT) : before,
    marked: query.slice(start, end),
    after: after.length > CONTEXT ? after.slice(0, CONTEXT) + "…" : after,
  };
}

/** The query with the suggestion of `error` in the place of the wrong name; `null` without one. */
export function withSuggestion(query: string, error: Pick<GraphQueryError, "offset" | "length" | "suggestion">): string | null {
  if (!error.suggestion) return null;
  // A variable can have any name; one that is no word needs its backticks.
  const name = /^[\p{L}_][\p{L}\p{N}_]*$/u.test(error.suggestion) ? error.suggestion : "`" + error.suggestion.replace(/`/g, "``") + "`";
  return query.slice(0, error.offset) + name + query.slice(error.offset + error.length);
}

// ── cells ──

/** A text of an SQL result that is the id of a concept or view of the model. */
export interface IdCell {
  kind: "id";
  id: string;
  /** "View" or the type of the concept. */
  type: string;
  name: string;
}

/** A cell of either language's result. */
export type Cell = GraphCell | IdCell;

/** What a cell's text needs to know from outside. */
export interface Names {
  /** A type's name for people. */
  label(kind: string): string;
  /** The name of an object, for the ends of an `IN_VIEW` step; `null` if it is gone. */
  name(id: string): string | null;
}

/** A cell as text, as docs/query-language.md writes results: for the file, the clipboard, sorting. */
export function cellText(cell: Cell, names: Names): string {
  switch (cell.kind) {
    case "null":
      return "";
    case "bool":
    case "number":
      return String(cell.value);
    case "text":
      return cell.value;
    case "id":
      return cell.id;
    case "list":
      return `[${cell.items.map((c) => cellText(c, names)).join(", ")}]`;
    case "concept":
      return cell.name || `(${names.label(cell.type)})`;
    case "view":
      return cell.name || "(View)";
    case "in-view":
      return `${names.name(cell.concept) ?? cell.concept} – ${names.name(cell.view) ?? cell.view}`;
    case "path":
      return cell.nodes.map((c) => cellText(c, names)).join(" – ");
  }
}

/** The ids of all concepts in these rows, also those inside lists and paths, each once. */
export function conceptIds(rows: Cell[][]): string[] {
  const ids = new Set<string>();
  const add = (cell: Cell) => {
    if (cell.kind === "concept" || (cell.kind === "id" && cell.type !== "View")) ids.add(cell.id);
    else if (cell.kind === "in-view") ids.add(cell.concept);
    else if (cell.kind === "list") cell.items.forEach(add);
    else if (cell.kind === "path") [...cell.nodes, ...cell.relationships].forEach(add);
  };
  for (const row of rows) row.forEach(add);
  return [...ids];
}

/**
 * The rows sorted by one column, equal ones in their old order: numbers before texts, texts as people
 * sort them in `lang` ("Release 2" before "Release 10"), `null` last in both directions.
 */
export function sortRows(rows: Cell[][], column: number, descending: boolean, lang: string, names: Names): Cell[][] {
  const collator = new Intl.Collator(lang, { numeric: true });
  const keyed = rows.map((row) => {
    const cell = row[column];
    return { row, key: cell.kind === "null" ? null : cell.kind === "number" ? cell.value : cellText(cell, names) };
  });
  const compare = (a: string | number, b: string | number): number => {
    if (typeof a === "number") return typeof b === "number" ? a - b : -1;
    return typeof b === "number" ? 1 : collator.compare(a, b);
  };
  keyed.sort((a, b) => {
    if (a.key === null || b.key === null) return Number(a.key === null) - Number(b.key === null);
    return descending ? compare(b.key, a.key) : compare(a.key, b.key);
  });
  return keyed.map((k) => k.row);
}

// ── from the depth analysis to a query ──

export interface DepthAnalysis {
  id: string;
  /** For the comment on top. */
  name: string;
  depth: number;
  direction: "out" | "in" | "both";
  /** Followed relationship types; empty = all. */
  relationshipKinds: string[];
  /** Element types neither reached nor passed through. */
  excludedKinds: string[];
}

const ESCAPES: Record<string, string> = { "\\": "\\\\", '"': '\\"', "\n": "\\n", "\r": "\\r", "\t": "\\t" };
const literal = (s: string) => `"${s.replace(/[\\"\n\r\t]/g, (c) => ESCAPES[c])}"`;

/**
 * The query that finds the same concepts, with the same depths, as the depth analysis
 * (`analysis::neighbourhood` in the core).
 *
 * Without excluded types that is a shortest path. With them it is not: `WHERE` looks at a shortest path
 * after it was found, so a way around an excluded element would be missed. Then the query goes one
 * step at a time and drops the excluded elements after each.
 */
export function analysisQuery(a: DepthAnalysis): string {
  const types = a.relationshipKinds.length ? ":" + a.relationshipKinds.map((k) => k.replace(/Relationship$/, "")).join("|") : "";
  const step = (repeat: string) => `${a.direction === "in" ? "<-" : "-"}[${types}${repeat}]${a.direction === "out" ? "->" : "-"}`;
  const start = `(start {id: ${literal(a.id)}})`;
  // A line break would end the comment.
  const name = a.name.replace(/\s+/g, " ").trim() || "the start";
  const comment = `// Up to ${a.depth} ${a.depth === 1 ? "step" : "steps"} from ${name}`;
  if (!a.excludedKinds.length) {
    return [comment, `MATCH p = shortestPath(${start}${step(`*1..${a.depth}`)}(n))`, "RETURN n, n.type AS type, length(p) AS depth", "ORDER BY depth"].join(
      "\n",
    );
  }
  const kept = (n: string) => `WHERE NOT ${n}:${a.excludedKinds.join("|")}`;
  const lines = [`${comment}, around the excluded types`, `MATCH ${start}${step("")}(n1) ${kept("n1")}`, "WITH DISTINCT n1, 1 AS depth1"];
  for (let i = 2; i <= a.depth; i++) {
    lines.push(`MATCH p = (n${i - 1})${step("*0..1")}(n${i}) ${kept(`n${i}`)}`, `WITH n${i}, min(depth${i - 1} + length(p)) AS depth${i}`);
  }
  // The way can lead back to the start.
  lines[lines.length - 1] += ` WHERE n${a.depth}.id <> ${literal(a.id)}`;
  lines.push(`RETURN n${a.depth} AS n, n${a.depth}.type AS type, depth${a.depth} AS depth`, "ORDER BY depth");
  return lines.join("\n");
}
