// WASM scale benchmark (backlog 80; budgets in docs/requirements/non-functional.md).
//
// The same commands as crates/archimate-core/examples/scale.rs, but through the WebAssembly
// package the browser uses (strings and objects cross the JS boundary), run in Node's V8, which
// is also Chrome's engine; SQL (28) with SQLite in the same process instead of a worker. Builds the large model one command at a time, checks PERF-1 in WASM
// (a command < 5 ms on average and at the 99th percentile) and PERF-5 (a graph query < 500 ms),
// times the calls the UI makes after every change (status, tree, validation, view, inspector), and
// writes the model to bench/out/large.archimate for the browser benchmark (bench/browser.spec.ts).
//
//   npm run wasm && node bench/wasm.mjs [elements]       (default 50,000)
//
// BEAM_BUDGET_FACTOR scales the budgets for slower machines. Exits with 1 if a budget is missed.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import sqlite3InitModule from "@sqlite.org/sqlite-wasm";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { sqlName } from "../src/query-text.ts";
import { SqlEngine } from "../src/sql/engine.ts";

const here = (p) => fileURLToPath(new URL(p, import.meta.url));
initSync({ module: readFileSync(here("../src/pkg/archimate_bg.wasm")) });

const n = Number(process.argv[2] ?? 50_000);
const factor = Number(process.env.BEAM_BUDGET_FACTOR ?? 1);
const PER_VIEW = 60;
const views = Math.max(1, Math.floor((n * 30) / 50 / PER_VIEW));
const TYPES = ["BusinessActor", "BusinessProcess", "ApplicationComponent", "ApplicationService", "Node", "Requirement"];

const phases = [];
function timed(name, count, f) {
  const each = new Float64Array(count);
  const out = new Array(count);
  const start = performance.now();
  for (let i = 0; i < count; i++) {
    const t = performance.now();
    out[i] = f(i);
    each[i] = performance.now() - t;
  }
  phases.push({ name, count, total: performance.now() - start, each: [...each].sort((a, b) => a - b) });
  return out;
}
function once(name, f) {
  const t = performance.now();
  const out = f();
  phases.push({ name, count: 1, total: performance.now() - t });
  return out;
}

const model = ArchiModel.newModel("Scale benchmark", 7n);
const elements = timed("create element", n, (i) => model.createConcept(TYPES[i % TYPES.length], `Element ${i}`));
const target = (i) => (i % 2 === 0 ? (i + 1) % n : (i * 7919 + 13) % n);
const relationships = timed("create relationship", n, (i) => model.createRelationship("AssociationRelationship", "", elements[i], elements[target(i)]));
const viewIds = timed("create view", views, (v) => model.createView(`View ${v}`));
const objects = timed("add element to view", views * PER_VIEW, (k) => {
  const j = k % PER_VIEW;
  return model.addElementToView(viewIds[Math.floor(k / PER_VIEW)], elements[k % n], 20 + (j % 10) * 150, 20 + Math.floor(j / 10) * 90, -1, -1);
});
const pairs = [];
for (let k = 0; k < objects.length; k++) if ((k % n) % 2 === 0 && k % PER_VIEW < PER_VIEW - 1 && (k % n) + 1 < n) pairs.push(k);
timed("add relationship to view", pairs.length, (p) => model.addRelationshipToView(relationships[pairs[p] % n], objects[pairs[p]], objects[pairs[p] + 1]));
timed("rename", 1000, (i) => model.rename(elements[(i * 37) % n], `Renamed ${i}`));
timed("set properties", 1000, (i) => model.setProperties(elements[(i * 53) % n], [{ key: "owner", value: `team ${i}` }]));
timed("move figure", 1000, (i) => model.setBounds([{ id: objects[(i * 29) % objects.length], x: 5, y: 5, width: 120, height: 55 }]));
timed("delete element (cascade)", 100, (i) => model.deleteFromModel([elements[(i * 499) % n]]));
timed("undo", 100, () => model.undo());
timed("redo", 100, () => model.redo());

// What the UI asks for: after a change that needs it (main.ts refresh), and for what the tree shows
// (story 54). The whole tree in one call is only the comparison: the UI does not fetch it.
once("ui: summary", () => model.summary());
once("ui: validate", () => model.validate());
once("whole model tree (not used by the UI)", () => model.tree());
once("ui: tree folders and views", () => [model.treeFolders(), model.treeViews()].map((json) => JSON.parse(json)));
const relations = JSON.parse(model.treeFolders()).find((f) => f.folder_type === "relations").id;
once("ui: a folder of 50,000 rows", () => JSON.parse(model.treeItems(relations)));
once("ui: rows after a rename", () => JSON.parse(model.treeAffected([elements[1]])));
once("ui: property keys", () => model.propertyKeys());
once("ui: render one view", () => model.renderView(viewIds[0]));
once("ui: inspector", () => model.inspect(elements[1]));
// Graph queries (23) for PERF-5; the same as in crates/archimate-core/examples/scale.rs.
const QUERIES = [
  ["query: 3 hops from a name", `MATCH (a {name: "Element 25"})-[*1..3]-(b) RETURN DISTINCT b`],
  ["query: 3 hops, two types", "MATCH (a:BusinessActor)-[*1..3]->(b:Requirement) RETURN a, b"],
  ["query: 3 hops, all paths counted", "MATCH (a:Element)-[*1..3]-(b) RETURN count(*)"],
  ["query: 3 steps, sorted", "MATCH (a)-->(b)-->(c)-->(d:Node) RETURN a.name, d.name ORDER BY d.name, a.name LIMIT 100"],
  ["query: most neighbours", "MATCH (a:ApplicationComponent)-[]-(b) RETURN a, count(b) AS n ORDER BY n DESC LIMIT 20"],
  ["query: nothing of a kind next to it", "MATCH (a:Node) WHERE NOT (a)--(:Requirement) RETURN count(a)"],
  ["query: elements per view", "MATCH (v:View)<-[:IN_VIEW]-(e:Element) RETURN v, count(e)"],
  ["query: farthest shortest path", `MATCH p = shortestPath((a {name: "Element 25"})-[*]-(b)) RETURN count(b), max(length(p))`],
];
for (const [name, query] of QUERIES) once(name, () => JSON.parse(model.graphQuery(query, undefined)));
// The last one goes much farther than 3 hops.
const slowestQuery = Math.max(...phases.filter((p) => p.name.startsWith("query:") && !p.name.includes("farthest")).map((p) => p.total));
// SQL (28): the page packs the tables, the worker fills them and answers.
const sqlite = await sqlite3InitModule();
const sql = new SqlEngine(sqlite);
const tables = ArchiModel.tableCatalogue().map(({ name, columns }) => ({ name, columns: columns.map(sqlName) }));
const packs = tables.map(({ name }) => once(`sql: pack ${name}`, () => model.packedTable(name)));
once("sql: fill all tables", () => tables.forEach((table, i) => sql.fill(table, packs[i])));
once("sql: indexes, first query", () => sql.query("SELECT 1"));
const SQL = [
  ["elements per type", "SELECT type, count(*) FROM elements GROUP BY type"],
  ["types at both ends", "SELECT s.type, r.type, t.type, count(*) FROM relations r JOIN elements s ON s.id = r.source JOIN elements t ON t.id = r.target GROUP BY 1, 2, 3"],
  ["3 hops counted", "SELECT count(*) FROM relations a JOIN relations b ON b.source = a.target JOIN relations c ON c.source = b.target"],
  ["on no view", "SELECT count(*) FROM elements e WHERE NOT EXISTS (SELECT 1 FROM view_objects o WHERE o.element = e.id)"],
  ["most relationships", "SELECT e.id, count(*) AS n FROM elements e JOIN relations r ON e.id IN (r.source, r.target) GROUP BY e.id ORDER BY n DESC LIMIT 20"],
  ["10,000 rows, 16 columns", "SELECT * FROM relations"],
  ["sorted by a window", "SELECT type, name, row_number() OVER (PARTITION BY type ORDER BY name) AS n FROM elements ORDER BY n, type LIMIT 100"],
];
for (const [name, query] of SQL) once(`sql: ${name}`, () => sql.query(query));
console.log(`sql: tables ${(packs.reduce((sum, p) => sum + p.length, 0) / 1e6).toFixed(1)} MB, memory of SQLite ${(sqlite.wasm.heap8u().length / 1e6).toFixed(0)} MB`);
// Comparing two states (59), with its earlier state and the result as the UI reads it.
const before = once("model 1,000 versions ago", () => model.modelAt(model.version() - 1000));
const compared = once("compare: a small change", () => JSON.parse(ArchiModel.compare(before, model, false)));
if (!compared.changes.length) throw new Error("compare found nothing");
before.free();
const comparing = phases.at(-1).total;
// A script run (50): the worker opens a copy and sends back what the script changed; only the first
// and the last step hold up the page.
const scriptXml = once("script: model for the worker", () => model.toXml());
const copy = once("script: open the copy (worker)", () => ArchiModel.fromXml(scriptXml, 5n));
for (let i = 0; i < 10_000; i++) copy.createConcept("Node", `By the script ${i}`);
const scriptChanges = once("script: 10,000 new elements (worker)", () => copy.changes());
copy.free();
once("script: apply 10,000 new elements", () => model.applyChanges(scriptChanges, "Script", model.summary().id));
console.log(`script: ${(scriptXml.length / 1e6).toFixed(1)} MB to the worker, ${(scriptChanges.length / 1e6).toFixed(1)} MB back`);
model.undo();
const empty = ArchiModel.newModel("Empty", 3n);
const all = once("compare: the whole model is new", () => JSON.parse(ArchiModel.compare(empty, model, true)));
console.log(`compare: ${compared.changes.length} changes; whole model ${all.changes.length} changes`);
empty.free();
const bytes = once("save file", () => model.toBytes());
once("open file", () => ArchiModel.fromBytes(bytes, 1n).free());

mkdirSync(here("out"), { recursive: true });
writeFileSync(here("out/large.archimate"), bytes);

const ms = (v) => v.toFixed(v < 10 ? 3 : 1);
const pct = (p, q) => p.each[Math.round((p.each.length - 1) * q)];
console.log(`WASM benchmark: ${n} elements, ${n} relationships, ${views} views, ${objects.length} objects; file ${(bytes.length / 1e6).toFixed(1)} MB`);
console.log(`${"phase".padEnd(38)} ${"count".padStart(7)} ${"total ms".padStart(10)} ${"avg ms".padStart(9)} ${"p99 ms".padStart(9)} ${"max ms".padStart(9)}`);
let ok = true;
const results = [];
for (const p of phases) {
  if (!p.each) {
    console.log(`${p.name.padEnd(38)} ${String(p.count).padStart(7)} ${ms(p.total).padStart(10)}`);
    results.push({ phase: p.name, totalMs: p.total });
    continue;
  }
  const avg = p.total / p.count;
  const p99 = pct(p, 0.99);
  const max = p.each[p.each.length - 1];
  // PERF-1 in WASM: a command < 5 ms (average and 99th percentile).
  const within = avg < 5 * factor && p99 < 5 * factor;
  ok &&= within;
  console.log(
    `${p.name.padEnd(38)} ${String(p.count).padStart(7)} ${ms(p.total).padStart(10)} ${ms(avg).padStart(9)} ${ms(p99).padStart(9)} ${ms(max).padStart(9)}${within ? "" : "  ✗ PERF-1"}`,
  );
  results.push({ phase: p.name, count: p.count, totalMs: p.total, avgMs: avg, p99Ms: p99, maxMs: max });
}
// PERF-5: a query over up to 3 hops < 500 ms.
const queriesWithin = slowestQuery < 500 * factor;
ok &&= queriesWithin;
console.log(`PERF-5: slowest query ${ms(slowestQuery)} ms (budget ${500 * factor} ms)${queriesWithin ? "" : "  ✗"}`);
// PERF-9: comparing with a small change < 1 s.
const compareWithin = comparing < 1000 * factor;
ok &&= compareWithin;
console.log(`PERF-9: compare ${ms(comparing)} ms (budget ${1000 * factor} ms)${compareWithin ? "" : "  ✗"}`);
writeFileSync(here("out/wasm.json"), JSON.stringify({ n, factor, results }, null, 2));
if (!ok) process.exit(1);
