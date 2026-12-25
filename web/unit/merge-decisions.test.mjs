// What the user decides about a merge (story 177), with merges of the real core: the last click counts,
// for one conflict, an object, a kind or all; and what is asked again when the open model was changed.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";
import { MergeChoices } from "../src/merge-decisions.ts";

const file = (path) => readFileSync(fileURLToPath(new URL(path, import.meta.url)));
initSync({ module: file("../src/pkg/archimate_bg.wasm") });
const BASIC = file("../../tests/fixtures/basic.archimate");

const idOf = (model, name) => {
  const hits = JSON.parse(model.search({ text: name, in_name: true, in_documentation: false, in_properties: false, property_key: null, scope: "elements" }));
  return hits.find((h) => h.name === name).id;
};

/** The sample, worked on: Customer with another name and documentation, Order renamed, a new component CRM. */
function version(side, seed) {
  const model = ArchiModel.fromBytes(BASIC, seed);
  const customer = idOf(model, "Customer");
  model.rename(customer, `Customer ${side}`);
  model.setDocumentation(customer, `By ${side}`);
  model.rename(idOf(model, "Order"), `Order ${side}`);
  model.createConcept("ApplicationComponent", "CRM");
  return model;
}

function merge(choices = new MergeChoices(), ours = version("ours", 11n)) {
  const [base, theirs] = [ArchiModel.fromBytes(BASIC, 1n), version("theirs", 23n)];
  const merged = ArchiModel.mergeVersions(base, ours, theirs, choices.toJson());
  const { comparison, conflicts } = JSON.parse(merged.plan(ours));
  // The page shows what the core does.
  for (const c of conflicts) assert.deepEqual([c.decided, c.chosen], [choices.of(c) !== null, choices.of(c) ?? c.default], c.id);
  return { ours, merged, comparison, conflicts, customer: idOf(base, "Customer") };
}
const chosen = (conflicts) => Object.fromEntries(conflicts.map((c) => [c.kind === "duplicate" ? "duplicate" : `${c.base.text}`, c.chosen]));

test("one, an object, a kind, all: the last click counts", () => {
  const { conflicts, customer } = merge();
  assert.deepEqual(conflicts.map((c) => c.kind).sort(), ["duplicate", "updateUpdate", "updateUpdate", "updateUpdate"]);
  const [name] = conflicts.filter((c) => c.objectId === customer && c.field === "name");
  const choices = new MergeChoices();
  assert.equal(choices.any, false);
  choices.one(name, "theirs");
  assert.equal(chosen(merge(choices).conflicts).Customer, "theirs");
  choices.object(customer, "ours", conflicts);
  assert.equal(choices.of(name), "ours");
  choices.kind("updateUpdate", "theirs", conflicts);
  assert.ok(conflicts.filter((c) => c.kind === "updateUpdate").every((c) => choices.of(c) === "theirs"));
  merge(choices);
  choices.all("ours");
  const all = merge(choices);
  assert.equal(all.comparison.changes.length, 1, "only their CRM: both stay");
  assert.equal(all.comparison.changes[0].after.name, "CRM");
});

test("two objects are one only if somebody says so", () => {
  const { conflicts } = merge();
  const twin = conflicts.find((c) => c.kind === "duplicate");
  const choices = new MergeChoices();
  choices.object(twin.objectId, "theirs", conflicts);
  assert.equal(choices.of(twin), "both");
  choices.kind("duplicate", "ours", conflicts);
  choices.all("theirs");
  const { comparison } = merge(choices);
  assert.ok(!comparison.changes.some((c) => c.change === "added"));
});

test("the open model was changed: another question is asked again, the others stay decided", () => {
  const before = merge();
  const { customer } = before;
  const choices = new MergeChoices();
  for (const c of before.conflicts) choices.one(c, c.kind === "duplicate" ? "both" : "theirs");
  const ours = version("ours", 11n);
  ours.rename(customer, "Somebody else's name");
  const now = merge(choices, ours).conflicts;
  const again = choices.movedOn(before.conflicts, now);
  assert.deepEqual(again, [`updateUpdate:${customer}:name`]);
  assert.deepEqual(now.filter((c) => !choices.of(c)).map((c) => c.id), again);
  assert.deepEqual(choices.movedOn(now, now), []);
});

test("the changes go into the open model as one step", () => {
  const choices = new MergeChoices();
  choices.all("theirs");
  const { ours, merged, comparison, customer } = merge(choices);
  const [before, version] = [ours.toXml(), ours.version()];
  assert.equal(ours.applyChanges(merged.changes(ours), "Merge", ours.summary().id), 0);
  assert.equal(ours.version(), version + 1);
  assert.equal(ours.inspect(customer).name, "Customer theirs");
  assert.ok(comparison.changes.length > 2);
  ours.undo();
  assert.equal(ours.toXml(), before);
});

test("what `beam merge3` wrote, merged with their version once more: what was taken from ours is asked again", () => {
  const first = merge();
  assert.equal(first.ours.applyChanges(first.merged.changes(first.ours), "Merge", first.ours.summary().id), 0);
  const again = merge(new MergeChoices(), first.ours);
  assert.deepEqual(
    again.conflicts.map((c) => c.id).sort(),
    first.conflicts.filter((c) => c.kind === "updateUpdate").map((c) => c.id).sort(),
  );
});

test("a file of another model", () => {
  const [a, b] = [ArchiModel.fromBytes(BASIC, 1n), ArchiModel.newModel("Other", 2n)];
  assert.throws(() => ArchiModel.mergeVersions(a, a, b, "{}"), /different-models/);
});
