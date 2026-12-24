// The logic of the Compare tab (story 59) that needs no page, with the real core: the tree of changes and
// its filter, the marks of a view, texts line by line, the table for the export, and models that are
// freed or cannot be read.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";
import { buildRows, diffLines, marksOf, noFilter, tableRows } from "../src/compare-rows.ts";

const file = (path) => readFileSync(fileURLToPath(new URL(path, import.meta.url)));
initSync({ module: file("../src/pkg/archimate_bg.wasm") });
const open = (path) => ArchiModel.fromBytes(file(`../../tests/fixtures/${path}`), 1n);
const compare = (before, after, anyway = false) => JSON.parse(ArchiModel.compare(before, after, anyway));

/** `level sign name`, one line per row. */
const drawn = ({ rows }) =>
  rows.map((r) => {
    const c = r.change;
    const name = r.type === "folder" ? r.folder.name : r.type === "view" ? r.view.name : ((c.after ?? c.before).name ?? (c.after ?? c.before).kind);
    return `${r.level} ${c ? c.change : "-"} ${name}`;
  });

test("the changes of two files saved by Archi as a tree by folder", () => {
  const c = compare(open("basic.archimate"), open("expected/structure.archimate"));
  assert.equal(c.related, true);
  const tree = buildRows(c, noFilter(), new Set());
  const lines = drawn(tree);
  const at = lines.indexOf("1 - Business");
  assert.deepEqual(lines.slice(at, at + 3), ["1 - Business", "2 added Actors", "3 moved Customer"]);
  assert.equal(tree.shown.length, c.changes.length);
  assert.equal(Object.values(tree.tally).reduce((a, b) => a + b), c.changes.length);
  // A closed folder hides its rows, not the changes: they are still exported and counted.
  const business = tree.rows[at];
  const closed = buildRows(c, noFilter(), new Set([business.key]));
  assert.equal(closed.rows.length, tree.rows.length - 2);
  assert.equal(closed.shown.length, tree.shown.length);
  assert.equal(closed.rows[at].count, 2);
});

test("the filter leaves out folders with nothing in them and counts what it would show", () => {
  const model = open("basic.archimate");
  const customer = JSON.parse(model.search({ text: "Customer", in_name: true, in_documentation: false, in_properties: false, property_key: null, scope: "elements" }))[0].id;
  const before = model.modelAt(0);
  model.rename(customer, "Client");
  const view = JSON.parse(model.treeViews())[0].id;
  const figure = model.renderView(view).nodes[0];
  model.setBounds([{ id: figure.id, x: 1, y: 2, width: figure.width, height: figure.height }]);
  const c = compare(before, model);
  assert.deepEqual(drawn(buildRows(c, noFilter(), new Set())), ["1 - Business", "2 changed Client", "1 - Views", "2 - Main View", "3 moved Client"]);
  const meaning = buildRows(c, { ...noFilter(), hideLayout: true }, new Set());
  assert.deepEqual(drawn(meaning), ["1 - Business", "2 changed Client"]);
  assert.deepEqual(meaning.tally, { added: 0, removed: 0, changed: 1, moved: 0 });
  const off = buildRows(c, { ...noFilter(), off: new Set(["changed"]) }, new Set());
  assert.deepEqual(drawn(off), ["1 - Views", "2 - Main View", "3 moved Client"]);
  assert.equal(off.tally.changed, 1, "the chip of a hidden kind still says how many there are");
  // The name before counts, too.
  assert.equal(buildRows(c, { ...noFilter(), text: "customer", group: "elements" }, new Set()).shown.length, 1);
  assert.deepEqual(buildRows(c, { ...noFilter(), group: "relationships" }, new Set()).rows, []);
  // On the view: the figure itself, and that its element has another name.
  const marks = marksOf(c, view);
  assert.deepEqual([...marks.own.keys()], [figure.id]);
  assert.deepEqual([...marks.concepts.keys()], [customer]);
  assert.equal(marksOf(c, "another").own.size, 0);
  // The state before is a model of its own.
  assert.equal(before.inspect(customer).name, "Customer");
  before.free();
  assert.equal(model.inspect(customer).name, "Client");
});

test("states that are not there any more", () => {
  const model = open("basic.archimate");
  assert.equal(model.firstVersion(), 0);
  assert.equal(model.savedVersion(), 0);
  assert.equal(model.modelAt(3), undefined);
  const id = JSON.parse(model.treeViews())[0].id;
  model.rename(id, "One");
  model.rename(id, "Two");
  // A copy kept without the history before its base.
  const kept = ArchiModel.restore(model.workingCopyBytes(), 2, "[]", undefined, 5n);
  assert.equal(kept.firstVersion(), 2);
  assert.equal(kept.savedVersion(), undefined);
  assert.equal(kept.modelAt(1), undefined);
});

test("texts line by line", () => {
  const marks = (a, b) => diffLines(a, b).map((l) => ({ same: " ", added: "+", removed: "-" })[l.mark] + l.text);
  assert.deepEqual(marks("a\nb\nc", "a\nx\nc"), [" a", "-b", "+x", " c"]);
  assert.deepEqual(marks("a\nb\nc\nd", "b\nd\ne"), ["-a", " b", "-c", " d", "+e"]);
  assert.deepEqual(marks("same", "same"), [" same"]);
  assert.deepEqual(marks("", "new"), ["-", "+new"]);
  assert.deepEqual(marks("a\r\nb", "a\nb"), [" a", " b"]);
  // Both sides come back whole, whatever the texts are.
  let seed = 7;
  const next = (n) => (seed = (seed * 16807) % 2147483647) % n;
  for (let round = 0; round < 200; round++) {
    const text = () => Array.from({ length: next(12) }, () => "abc"[next(3)]).join("\n");
    const [a, b] = [text(), text()];
    const lines = diffLines(a, b);
    const side = (not) => lines.filter((l) => l.mark !== not).map((l) => l.text).join("\n");
    assert.deepEqual([side("added"), side("removed")], [a, b]);
  }
  // Long texts without a common part do not take forever.
  const long = (c) => Array.from({ length: 20_000 }, (_, i) => c + i).join("\n");
  assert.equal(diffLines(long("a"), long("b")).length, 40_000);
});

test("the table has a row per field with the place of the object", () => {
  const c = compare(open("basic.archimate"), open("expected/properties-edits.archimate"));
  const texts = { object: (k) => k, change: (k) => k, type: (k) => k, field: (f) => `${f.field} ${f.key ?? ""}`.trim(), value: (f, side) => f[side] ?? "" };
  const { shown } = buildRows(c, noFilter(), new Set());
  const rows = tableRows(c, shown, texts);
  assert.ok(rows.every((r) => r.length === 10));
  const owner = rows.find((r) => r[3] === "Customer" && r[7] === "property Owner");
  assert.deepEqual([owner[0], owner[1], owner[2], owner[5], owner[8], owner[9]], ["changed", "element", "BusinessActor", "Business", "", "Sales"]);
});

test("an Open Exchange file of the same model has its ids", () => {
  const oef = ArchiModel.fromOef(file("../../tests/fixtures/exchange/basic.xml").toString(), 3n);
  const c = compare(oef, open("basic.archimate"));
  assert.equal(c.related, true);
  assert.equal(c.shared, c.after.elements + c.after.relationships + c.after.views);
});

test("a file that cannot be read says why, and the core goes on", () => {
  const model = open("basic.archimate");
  const read = (text) => () => ArchiModel.fromBytes(new TextEncoder().encode(text), 1n);
  assert.throws(read("<archimate:model>"), /XML error/);
  assert.throws(read("<html/>"), /not an Archi model/);
  assert.throws(read("<folder>".repeat(500_000)), /inside each other/);
  assert.throws(read("PK\u0003\u0004"), /bad archive/);
  assert.equal(compare(model, model).changes.length, 0);
});
