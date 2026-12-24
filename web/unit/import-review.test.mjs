// Import with a review (backlog 61) through the WebAssembly API the UI uses: plan, confirm, check,
// apply. What the core does with it is tested in crates/archimate-core/tests/import_review.rs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";

const here = (p) => fileURLToPath(new URL(p, import.meta.url));
initSync({ module: readFileSync(here("../src/pkg/archimate_bg.wasm")) });
const fixture = (name) => readFileSync(here(`../../tests/fixtures/${name}`));
const open = () => ArchiModel.fromBytes(fixture("basic.archimate"), 5n);

/** The error an API call ends with, as the UI reads it. */
function refused(f) {
  try {
    f();
  } catch (e) {
    return JSON.parse(e.message);
  }
  assert.fail("not refused");
}

test("plan a model, reject an element, apply the rest", () => {
  const model = open();
  const before = model.toBytes();
  const review = model.planImportModel(fixture("exchange/merge-source.archimate"), { source: "other.archimate", update: true });
  const plan = JSON.parse(review.plan());
  assert.deepEqual(model.toBytes(), before);
  assert.equal(plan.label, "Import Model: other.archimate");
  assert.deepEqual(plan.conflicts, []);
  const added = plan.comparison.changes.find((c) => c.change === "added" && c.object === "element");
  assert.equal(added.after.name, "Payment Gateway");

  const selection = { reject: [added.id], rules: [{ object: "folder", change: "added" }] };
  const checked = JSON.parse(model.checkImport(review, selection));
  assert.ok(checked.leftOut.length > 0 && checked.leftOut.every((c) => c.needs.length > 0));
  assert.deepEqual(model.toBytes(), before);
  assert.deepEqual(JSON.parse(model.applyImport(review, selection)), checked);
  assert.equal(model.version(), 1);
  assert.equal(model.history().undo, "Import Model: other.archimate");
  assert.equal(model.undo(), "Import Model: other.archimate");
  assert.deepEqual(model.toBytes(), before);
  review.free();
});

test("a suggestion becomes a match when it is confirmed", () => {
  const model = open();
  const rows = "ID,Type,Name,Documentation,Specialization\nx1,BusinessActor,Custommer,New text,\n";
  const review = model.planImportCsv(rows, undefined, undefined, { similarNames: true });
  const plan = JSON.parse(review.plan());
  assert.equal(plan.matches.length, 0);
  const { imported, similar } = plan.suggestions[0];
  assert.deepEqual([imported, similar[0].name], ["x1", "Customer"]);
  const again = model.planImportAgain(review, { confirmed: [{ imported, existing: similar[0].id }] });
  const change = JSON.parse(again.plan()).comparison.changes[0];
  assert.deepEqual([change.id, change.change], [similar[0].id, "changed"]);
});

test("errors say what is wrong", () => {
  const model = open();
  assert.equal(refused(() => model.planImportModel(new TextEncoder().encode("<html/>"), {})).error, "import");
  assert.equal(refused(() => model.planImportOef("<x/>", 1n, {})).error, "import");
  const source = fixture("exchange/merge-source.archimate");
  assert.deepEqual(
    refused(() => model.planImportModel(source, { baseVersion: 7 })),
    { error: "no-base" },
  );
  const review = model.planImportModel(source, { update: true, baseVersion: 0 });
  const change = JSON.parse(review.plan()).comparison.changes.find((c) => c.object === "element" && c.fields.some((f) => f.field === "name"));
  model.rename(change.id, "Meanwhile");
  assert.deepEqual(
    refused(() => model.applyImport(review, {})),
    { error: "outdated" },
  );
  assert.equal(model.version(), 1);
});
