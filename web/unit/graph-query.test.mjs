// Graph queries (23) through the WebAssembly package: the shape of results and errors that reaches
// JavaScript, and that nested or explosive queries end with an error on the stack a browser has. What
// the language means is tested in crates/archimate-core/tests/graph_query.rs.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";

const file = (path) => readFileSync(fileURLToPath(new URL(path, import.meta.url)));
initSync({ module: file("../src/pkg/archimate_bg.wasm") });
const model = ArchiModel.fromXml(file("../../tests/fixtures/basic.archimate").toString(), 1n);

const ask = (query, options) => JSON.parse(model.graphQuery(query, options));
function error(query, options) {
  try {
    model.graphQuery(query, options);
  } catch (e) {
    return JSON.parse(e.message);
  }
  assert.fail(`accepted: ${query}`);
}

test("a result has columns and typed cells", () => {
  const result = ask(`MATCH (a:ApplicationComponent) RETURN a, a.prop["cost"] AS cost, toInteger(a.prop["cost"]) / 3.0, a.documentation, [true]`);
  assert.deepEqual(result.columns, ["a", "cost", `toInteger(a.prop["cost"]) / 3.0`, "a.documentation", "[true]"]);
  assert.deepEqual(result.rows, [
    [
      { kind: "concept", id: "id-88c9cc95755d454098410afb3d7f6ff4", name: "Shop App", type: "ApplicationComponent" },
      { kind: "text", value: "1000" },
      { kind: "number", value: 1000 / 3 },
      { kind: "null" },
      { kind: "list", items: [{ kind: "bool", value: true }] },
    ],
  ]);
  assert.equal(result.truncated, false);
});

test("options are optional, one by one", () => {
  assert.equal(ask("MATCH (n:Element) RETURN n").rows.length, 13);
  const cut = ask("MATCH (n:Element) RETURN n", { max_rows: 2 });
  assert.deepEqual([cut.rows.length, cut.truncated], [2, true]);
  assert.equal(error("MATCH (n:Element) RETURN n", { max_steps: 5 }).code, "limit");
});

test("an error marks its place as JavaScript counts", () => {
  const query = `MATCH (n:Element {name: "😀"}) WHERE n.nam = 1 RETURN n`;
  const e = error(query);
  assert.deepEqual([e.code, e.suggestion], ["unknown-name", "name"]);
  assert.equal(query.slice(e.offset, e.offset + e.length), "nam");
});

test("deep and explosive queries end", () => {
  const nested = (open, close, n) => `RETURN ${open.repeat(n)}1${close.repeat(n)}`;
  ask(nested("(", ")", 60));
  ask(nested("[", "]", 15));
  ask(`MATCH (n:Goal) RETURN ${"EXISTS { (n) WHERE ".repeat(20)}true${" }".repeat(20)}`);
  ask(`MATCH (:Element)${"--()".repeat(48)} RETURN 1 LIMIT 1`);
  assert.equal(error(nested("(", ")", 5000)).code, "limit");
  assert.equal(error(nested("coalesce(", ")", 5000)).code, "limit");
  assert.equal(error("MATCH (a), (b), (c), (d), (e), (f) RETURN count(*)").code, "limit");
  // The module still works.
  assert.equal(ask("RETURN 1").rows.length, 1);
});
