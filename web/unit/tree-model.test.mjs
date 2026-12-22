// The model tree's order and labels (story 103) against Archi: tests/build-fixture-tree-order.ajs
// sorted the folders of tests/fixtures/tree-order.archimate with Archi's comparator and Java's
// Collator (English and German) into tests/fixtures/expected/tree-order.txt.
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { Collation, sortTree } from "../src/tree-model.ts";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const read = (path) => readFileSync(new URL(`../../tests/${path}`, import.meta.url), "utf8");
const ORDER = read("fixtures/tree-order.archimate");
const BASIC = read("fixtures/basic.archimate");

function find(nodes, name) {
  for (const n of nodes) {
    if (n.kind === "folder" && n.name === name) return n;
    const inner = find(n.children, name);
    if (inner) return inner;
  }
  return null;
}

// Where Java's second level (accents and the ignored white space and dashes, by weight) can't be
// rebuilt from Intl.Collator: Java puts "Äb" between "a b" and "a-b", Beam after both.
const KNOWN = [["|Äb|a-b|", "|a-b|Äb|"]];

test("folders sort like Archi's tree with Java's Collator, English and German", () => {
  const model = ArchiModel.fromXml(ORDER, 1n);
  const lines = read("fixtures/expected/tree-order.txt").trim().split("\n");
  assert.equal(lines.length, 8);
  for (const line of lines) {
    const [lang, folder, ...labels] = line.split("|");
    let expected = `|${labels.join("|")}|`;
    for (const [java, beam] of KNOWN) expected = expected.replace(java, beam);
    const tree = sortTree(model.tree(), new Collation(lang));
    const node = find(tree, folder);
    assert.ok(node, folder);
    assert.equal(`|${node.children.map((c) => c.label).join("|")}|`, expected, `${lang} ${folder}`);
  }
});

test("top-level folders keep the model's order; user folders come first and are sorted", () => {
  const tree = sortTree(ArchiModel.fromXml(ORDER, 1n).tree(), new Collation("en"));
  assert.deepEqual(
    tree.map((f) => f.name),
    ["Strategy", "Business", "Application", "Technology & Physical", "Motivation", "Implementation & Migration", "Other", "Relations", "Views"],
  );
  const business = tree[1].children;
  assert.deepEqual(
    business.filter((n) => n.kind === "folder").map((n) => n.name),
    ["_folder", "10 folder", "9 folder", "Äpfel", "apple", "Apple", "Coded", "zoo"],
  );
  assert.ok(business.findIndex((n) => n.kind !== "folder") === 8, "folders first");
});

test("labels like Archi's: default names, relationship ends, unused concepts", () => {
  const tree = ArchiModel.fromXml(BASIC, 1n).tree();
  const all = [];
  const walk = (nodes) => nodes.forEach((n) => (all.push(n), walk(n.children)));
  walk(tree);
  const row = (label) => all.find((n) => n.label + (n.ends ?? "") === label);
  // Unnamed relationship: the default name, then the ends' names (or theirs).
  assert.ok(row("Assignment relation (Customer - Buyer)"));
  assert.ok(row("performs (Buyer - Place Order)"));
  // An unnamed element: its default name; it is on a view, so not unused.
  assert.equal(row("Junction").unused, false);
  // "Grow Revenue" is only on Second View: used. "Shop Rollout" is on no view.
  assert.equal(row("Grow Revenue").unused, false);
  assert.equal(row("Shop Rollout").unused, true);
  // Views and folders are never "unused".
  assert.equal(row("Main View").unused, false);
  assert.ok(all.filter((n) => n.kind === "folder").every((n) => !n.unused && n.ends === null));
});
