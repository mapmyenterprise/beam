// The logic of the graph query panel (23.2) that needs no page, with the real core: the example queries
// run, the query of the depth analysis (27) finds what the analysis finds, and a result as CSV.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";
import { analysisQuery, cellText, conceptIds, errorPlace, EXAMPLES, sortRows, withSuggestion } from "../src/query-text.ts";

const file = (path) => readFileSync(fileURLToPath(new URL(path, import.meta.url)));
initSync({ module: file("../src/pkg/archimate_bg.wasm") });
const basic = ArchiModel.fromXml(file("../../tests/fixtures/basic.archimate").toString(), 1n);

const ask = (query, model = basic) => JSON.parse(model.graphQuery(query, undefined));
function error(query) {
  try {
    basic.graphQuery(query, undefined);
  } catch (e) {
    return JSON.parse(e.message);
  }
  assert.fail(`accepted: ${query}`);
}
const names = { label: (kind) => kind, name: (id) => (id === "gone" ? null : `<${id}>`) };
const T = (value) => ({ kind: "text", value });
const N = (value) => ({ kind: "number", value });
const NULL = { kind: "null" };

test("every example of the help runs, and most find something in the sample", () => {
  const empty = Object.entries(EXAMPLES).filter(([, query]) => ask(query).rows.length === 0);
  assert.deepEqual(
    empty.map(([name]) => name),
    ["unserved", "property"],
  );
});

test("the place of an error: line, column and the marked part", () => {
  const query = "MATCH (n:Element)\nWHERE n.nam = 1\nRETURN n";
  const e = error(query);
  assert.deepEqual(errorPlace(query, e.offset, e.length), { line: 2, column: 9, before: "WHERE n.", marked: "nam", after: " = 1" });
  // At the end, in an empty query, and over more than one line.
  assert.deepEqual(errorPlace("MATCH (n)", 9, 0), { line: 1, column: 10, before: "MATCH (n)", marked: "", after: "" });
  assert.deepEqual(errorPlace("a\n", 2, 0), { line: 2, column: 1, before: "", marked: "", after: "" });
  assert.deepEqual(errorPlace("\na", 0, 0), { line: 1, column: 1, before: "", marked: "", after: "" });
  assert.deepEqual(errorPlace("", 0, 0), { line: 1, column: 1, before: "", marked: "", after: "" });
  assert.deepEqual(errorPlace("ab\ncd", 1, 4), { line: 1, column: 2, before: "a", marked: "b", after: "" });
  const long = errorPlace("x".repeat(500), 200, 3);
  assert.deepEqual([long.column, long.before.length, long.marked, long.after.length], [201, 61, "xxx", 61]);
});

test("a suggestion takes the place of the wrong name, in backticks if it has to", () => {
  for (const [wrong, right] of [
    ["MATCH (n:Elemnt) RETURN n", "MATCH (n:Element) RETURN n"],
    ['MATCH (n {name: "😀"}) RETURN n.nam', 'MATCH (n {name: "😀"}) RETURN n.name'],
    ["MATCH (`my node`) RETURN mynode", "MATCH (`my node`) RETURN `my node`"],
  ]) {
    const fixed = withSuggestion(wrong, error(wrong));
    assert.equal(fixed, right);
    ask(fixed);
  }
  assert.equal(withSuggestion("RETURN 1 +", error("RETURN 1 +")), null);
});

test("cells as text, and the concepts of a result", () => {
  const actor = { kind: "concept", id: "a", name: "Buyer", type: "BusinessActor" };
  const flow = { kind: "concept", id: "f", name: "", type: "FlowRelationship" };
  const view = { kind: "view", id: "v", name: "Main" };
  const inView = { kind: "in-view", concept: "x", view: "gone" };
  const path = { kind: "path", nodes: [actor, view], relationships: [inView] };
  const list = { kind: "list", items: [flow, T("b"), NULL, { kind: "list", items: [] }] };
  assert.deepEqual(
    [NULL, { kind: "bool", value: false }, N(1.5), actor, flow, view, inView, path, list].map((c) => cellText(c, names)),
    ["", "false", "1.5", "Buyer", "(FlowRelationship)", "Main", "<x> – gone", "Buyer – Main", "[(FlowRelationship), b, , []]"],
  );
  assert.deepEqual(conceptIds([[view, list], [path], [actor]]), ["f", "a", "x"]);
});

test("sorting: numbers, then texts as people read them, null last both ways, equal rows stay", () => {
  const rows = [
    [T("Release 10"), N(1)],
    [NULL, N(2)],
    [T("release 2"), N(3)],
    [N(7), N(4)],
    [N(-1), N(5)],
    [T("Release 10"), N(6)],
    [T("Ärger"), N(7)],
  ];
  const order = (descending) => sortRows(rows, 0, descending, "de", names).map((r) => r[1].value);
  assert.deepEqual(order(false), [5, 4, 7, 3, 1, 6, 2]);
  assert.deepEqual(order(true), [1, 6, 3, 7, 4, 5, 2]);
});

test("a result as CSV: quoted, numbers as they are, guarded against formulas", () => {
  const rows = [
    ["=1+1", -3, 0.25],
    ['say "hi"\r\nthere', "", "Käse"],
  ];
  const csv = (options) => new TextDecoder("utf-8", { ignoreBOM: true }).decode(ArchiModel.rowsToCsv(["@a", "b", "c"], JSON.stringify(rows), options));
  assert.equal(
    csv({ delimiter: ";", excel_compatible: true, encoding: "UTF-8 BOM" }),
    '﻿" @a";"b";"c"\r\n" =1+1";"-3";"0.25"\r\n"say ""hi""\r\nthere";"";"Käse"',
  );
  assert.match(csv({}), /^"@a","b","c"\r\n"=1\+1"/);
});

// ── the depth analysis as a query (27) ──

/** A small generator, the same on every run. */
function random(seed) {
  let s = seed;
  return (n) => ((s = (s * 48271) % 2147483647), s % n);
}

const ELEMENTS = ["BusinessActor", "BusinessProcess", "ApplicationComponent", "Node", "Junction"];
const RELATIONSHIPS = ["AssociationRelationship", "FlowRelationship", "ServingRelationship"];

/** Elements and relationships at random, relationships on relationships, self-loops and parallels included. */
function randomModel(seed) {
  const next = random(seed);
  const element = (i) => `<element xsi:type="archimate:${ELEMENTS[next(ELEMENTS.length)]}" name="E&quot;${i}" id="e${i}"/>`;
  const end = (i) => (i > 0 && next(5) === 0 ? `r${next(i)}` : `e${next(16)}`);
  const relationship = (i) => `<element xsi:type="archimate:${RELATIONSHIPS[next(3)]}" id="r${i}" source="${end(i)}" target="${end(i)}"/>`;
  const list = (n, make) => Array.from({ length: n }, (_, i) => make(i)).join("");
  return ArchiModel.fromXml(
    `<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="T" id="model" version="5.0.0">
<folder name="Elements" id="fe" type="business">${list(16, element)}</folder>
<folder name="Relations" id="fr" type="relations">${list(22, relationship)}</folder>
<folder name="Views" id="fv" type="diagrams"/></archimate:model>`,
    BigInt(seed),
  );
}

test("the query of a depth analysis finds the same concepts at the same depths", () => {
  const next = random(7);
  const some = (kinds) => kinds.filter(() => next(3) === 0);
  let found = 0;
  for (let seed = 1; seed <= 40; seed++) {
    const model = randomModel(seed);
    for (let k = 0; k < 60; k++) {
      const a = {
        id: next(6) === 0 ? `r${next(22)}` : `e${next(16)}`,
        name: 'E"1\nRETURN',
        depth: 1 + next(5),
        direction: ["out", "in", "both"][next(3)],
        relationshipKinds: next(2) ? some(RELATIONSHIPS) : [],
        excludedKinds: next(2) ? some(ELEMENTS) : [],
      };
      const analysis = model.neighbourhood({
        start: [a.id],
        depth: a.depth,
        direction: a.direction,
        relationship_kinds: a.relationshipKinds,
        exclude_element_kinds: a.excludedKinds,
      });
      const expected = analysis.concepts.filter((c) => c.depth > 0).map((c) => `${c.id} ${c.depth}`);
      const query = analysisQuery(a);
      const rows = ask(query, model).rows.map(([n, , depth]) => `${n.id} ${depth.value}`);
      assert.deepEqual(rows.sort(), expected.sort(), `model ${seed}\n${query}`);
      found += rows.length;
    }
    model.free();
  }
  assert.ok(found > 4000, `the models are connected: ${found}`);
});
