// The model tree kept up to date change by change (story 54) against the whole tree: after every
// random command, undo and redo the loaded folders, the views, the shown rows and the steps of the
// keys are those of `model.tree()`, sorted. No browser.
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { ModelSession } from "../src/session.ts";
import { TreeData } from "../src/tree-data.ts";
import { Collation, sortTree } from "../src/tree-model.ts";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const read = (name) => readFileSync(new URL(`../../tests/fixtures/${name}`, import.meta.url), "utf8");

/** Deterministic random numbers, so a failing run can be repeated. */
function random(seed) {
  let x = BigInt(seed) * 0x9e3779b97f4a7c15n + 1n;
  const next = () => {
    x ^= (x << 13n) & 0xffffffffffffffffn;
    x ^= x >> 7n;
    x ^= (x << 17n) & 0xffffffffffffffffn;
    return x;
  };
  const below = (n) => Number(next() % BigInt(Math.max(1, n)));
  return { below, pick: (list) => list[below(list.length)] };
}

const row = ({ id, name, label, ends, unused, kind, folder_type, top }) => ({
  id,
  name,
  label,
  ends: ends ?? null, // `tree()` leaves out what is not set, the rows have `null`
  unused,
  kind,
  folder_type: folder_type ?? null,
  top,
});

/** Compare what `tree` holds with the sorted whole tree. */
function check(tree, model, collation, open, context) {
  const whole = sortTree(model.tree(), collation);
  const root = model.summary().id;
  const shown = [root];
  const all = [root];
  const views = [];
  const visit = (nodes, parent, visible) => {
    const folders = nodes.filter((n) => n.kind === "folder");
    const items = nodes.filter((n) => n.kind !== "folder");
    assert.deepEqual(
      tree.foldersIn(parent),
      folders.map((n) => n.id),
      `${context}: folders`,
    );
    if (parent) {
      assert.equal(tree.itemCount(parent), items.length, `${context}: count`);
      if (tree.isLoaded(parent))
        assert.deepEqual(
          tree.items(parent).map((e) => row(e.row)),
          items.map(row),
          `${context}: rows of a loaded folder`,
        );
    }
    for (const n of nodes) {
      all.push(n.id);
      if (visible) shown.push(n.id);
      if (n.kind === "view") views.push(n);
      if (n.kind === "folder") {
        assert.deepEqual(row(tree.row(n.id)), row(n), `${context}: folder`);
        visit(n.children, n.id, visible && open.has(n.id));
      }
    }
  };
  visit(whole, null, true);
  assert.equal(tree.views.size, views.length, `${context}: views`);
  for (const v of views) assert.deepEqual(row(tree.views.get(v.id)), row(v), `${context}: view`);
  assert.equal(tree.firstView(), views[0]?.id ?? null, `${context}: first view`);
  return { shown, all, folders: tree.branch(null) };
}

function run(xml, seed, steps) {
  const session = new ModelSession();
  session.open(ArchiModel.fromXml(xml, BigInt(seed)), "x.archimate");
  const model = session.model;
  const collation = new Collation("en");
  const tree = new TreeData(collation);
  const { below, pick } = random(seed);
  tree.open(model, model.summary().id);
  session.subscribe((c) => {
    // The caller reads everything again when a folder has a label expression.
    if (c.rows === null || tree.expressions || model.treeHasExpressions()) tree.open(model, model.summary().id);
    else tree.update(c.rows);
  });
  const open = new Set(tree.branch(null).filter(() => below(3) > 0));
  const isOpen = (f) => open.has(f);
  const names = ["b", "a", "a", "", "Zoo", "a b", "a-b", "Ä"];
  for (let i = 0; i < steps; i++) {
    const rows = tree.branch(null).flatMap((f) => [f, ...JSON.parse(model.treeItems(f)).map((r) => r.id)]);
    const kind = (id) => tree.row(id).kind;
    const concepts = rows.filter((id) => !["folder", "view"].includes(kind(id)));
    const views = [...tree.views.keys()];
    const folders = tree.branch(null);
    const figures = views.flatMap((v) => model.renderView(v).nodes.map((n) => n.id));
    const name = pick(names);
    const commands = [
      () => ({ type: "createConcept", kind: pick(["BusinessActor", "Node", "Goal"]), name, folder: null }),
      () => ({ type: "createRelationship", kind: "AssociationRelationship", name, source: pick(concepts), target: pick(concepts), folder: null }),
      () => ({ type: "createFolder", parent: pick(folders), name }),
      () => ({ type: "createView", name, folder: null }),
      () => ({ type: "rename", id: pick(rows), name }),
      () => ({ type: "rename", id: pick(rows), name }),
      () => ({ type: "moveItemsToFolder", ids: [pick(rows), pick(rows)], folder: pick(folders) }),
      () => ({ type: "moveItemsToFolder", ids: [pick(rows)], folder: pick(folders) }),
      () => ({ type: "deleteModelObjects", ids: [pick(rows)] }),
      () => ({ type: "duplicate", ids: [pick(rows)] }),
      () => ({ type: "dropOnView", parent: pick(views), items: [pick(concepts)], x: 10, y: 10, connections: true, relations: [] }),
      () => ({ type: "deleteFromView", view: pick(views), ids: [pick(figures)] }),
      () => ({ type: "setFeature", ids: [pick(folders)], name: "labelExpression", value: below(2) ? "" : "${name} ${type}" }),
    ];
    const what = below(commands.length + 5);
    let context = `seed ${seed}, step ${i}`;
    if (what >= commands.length + 3) context += `: redo ${session.redo()}`;
    else if (what >= commands.length) context += `: undo ${session.undo()}`;
    else {
      const command = commands[what]();
      const result = session.dispatch(command);
      context += `: ${JSON.stringify(command)} ${JSON.stringify(result)}`;
    }
    if (below(4) === 0) tree.items(pick(tree.branch(null)));
    const { shown, all } = check(tree, model, collation, open, context);
    if (i % 5) continue;
    assert.deepEqual(tree.visible(isOpen), shown, `${context}: shown rows`);
    for (let k = 0; k < 6; k++) {
      const [a, b] = [below(shown.length), below(shown.length)];
      assert.deepEqual(tree.range(shown[a], shown[b], isOpen), shown.slice(Math.min(a, b), Math.max(a, b) + 1), `${context}: range`);
      assert.equal(tree.neighbour(shown[a], 1, isOpen), shown[Math.min(a + 1, shown.length - 1)], `${context}: next`);
      assert.equal(tree.neighbour(shown[a], -1, isOpen), shown[Math.max(a - 1, 0)], `${context}: previous`);
      const some = [pick(all), pick(all), pick(all), "no-such-id"];
      assert.deepEqual(
        tree.sorted(some),
        all.filter((id) => some.includes(id)),
        `${context}: tree order`,
      );
    }
    assert.equal(tree.neighbour(shown[0], Infinity, isOpen), shown.at(-1), `${context}: last`);
    assert.equal(tree.neighbour(shown.at(-1), -Infinity, isOpen), shown[0], `${context}: first`);
  }
}

test("loaded folders follow random commands, undo and redo like the whole tree", () => {
  for (let seed = 1; seed <= 12; seed++) run(read(seed % 2 ? "basic.archimate" : "tree-order.archimate"), seed, 150);
});

test("a script run and an import are taken over like any change", () => {
  const session = new ModelSession();
  session.open(ArchiModel.fromXml(read("basic.archimate"), 1n), "x.archimate");
  const model = session.model;
  const collation = new Collation("en");
  const tree = new TreeData(collation);
  tree.open(model, model.summary().id);
  tree.branch(null).forEach((f) => tree.items(f));
  session.subscribe((c) => tree.update(c.rows));
  const copy = ArchiModel.fromXml(model.toXml(), 2n);
  const idOf = (name) => copy.toXml().match(new RegExp(`name="${name}" id="([^"]+)"`))[1];
  copy.rename(idOf("Customer"), "Zebra");
  copy.rename(idOf("Order Service"), "An Order Service");
  session.change((m) => m.applyChanges(copy.changes(), "Script", copy.summary().id));
  check(tree, model, collation, new Set(), "script");
  assert.ok(tree.items(tree.tops.find((f) => tree.row(f).name === "Relations")).some((e) => e.row.ends === " (Zebra - Buyer)"));
  session.change((m) => m.importCsv('"ID","Type","Name","Documentation","Specialization"\n"new-1","BusinessActor","Aaa","",""\n', undefined, undefined));
  check(tree, model, collation, new Set(), "import");
  session.undo();
  session.undo();
  check(tree, model, collation, new Set(), "undone");
});
