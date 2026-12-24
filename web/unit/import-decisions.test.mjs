// What the user decides in an import review (story 61.2), with plans of the real core: objects, fields,
// kinds and drawings, the selection made of it, and what becomes of a decision when the import is
// planned again.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ArchiModel, initSync } from "../src/pkg/archimate.js";
import { ImportDecisions, canChoose } from "../src/import-decisions.ts";

const file = (path) => readFileSync(fileURLToPath(new URL(path, import.meta.url)));
initSync({ module: file("../src/pkg/archimate_bg.wasm") });
const basic = () => ArchiModel.fromBytes(file("../../tests/fixtures/basic.archimate"), 5n);

/** The id of the element called `name`. */
const idOf = (model, name) => {
  const hits = JSON.parse(model.search({ text: name, in_name: true, in_documentation: false, in_properties: false, property_key: null, scope: "elements" }));
  return hits.find((h) => h.name === name).id;
};

/** A copy of the sample that was worked on: an element with two other fields, a new one, and Main View renamed and drawn again. */
function source() {
  const model = basic();
  const customer = idOf(model, "Customer");
  model.rename(customer, "Client");
  model.setDocumentation(customer, "Theirs");
  const view = JSON.parse(model.treeViews()).find((v) => v.name === "Main View").id;
  model.rename(view, "Overview");
  const figure = model.renderView(view).nodes[0];
  model.setBounds([{ id: figure.id, x: 1, y: 2, width: figure.width, height: figure.height }]);
  return { model, customer, view, bytes: () => model.toBytes() };
}

const plan = (review) => JSON.parse(review.plan());
const change = (p, id) => p.comparison.changes.find((c) => c.id === id);
const field = (c, name) => c.fields.find((f) => f.field === name);
const nothing = { asArchi: false, reject: [], rules: [], accept: [], fields: [], drawings: [] };

function planned(bytes, options = { update: true }) {
  const model = basic();
  const review = model.planImportModel(bytes, options);
  const p = plan(review);
  const decisions = new ImportDecisions();
  decisions.setPlan(p);
  return { model, review, p, decisions };
}

test("nothing decided: everything is taken and the core gets an empty selection", () => {
  const { p, decisions } = planned(source().bytes());
  assert.equal(decisions.any, false);
  assert.deepEqual(decisions.selection(), nothing);
  assert.ok(p.comparison.changes.every((c) => decisions.state(c) === "on"));
  assert.ok(decisions.kinds().every((k) => k.state === "on"));
  assert.equal(decisions.counts().taken, p.comparison.changes.length);
});

test("fields one by one; all of them left out are the object left out", () => {
  const s = source();
  const { model, review, p, decisions } = planned(s.bytes());
  const c = change(p, s.customer);
  decisions.setField(c, field(c, "name"), false);
  assert.equal(decisions.state(c), "some");
  assert.deepEqual([decisions.field(c, field(c, "name")), decisions.field(c, field(c, "documentation"))], ["off", "on"]);
  assert.deepEqual(decisions.selection(), { ...nothing, fields: [{ id: s.customer, field: "name", key: null }] });
  decisions.setField(c, field(c, "documentation"), false);
  assert.equal(decisions.state(c), "off");
  assert.deepEqual(decisions.selection(), { ...nothing, reject: [s.customer] });
  // One of them back: the object comes in with that field only.
  decisions.setField(c, field(c, "documentation"), true);
  assert.deepEqual(decisions.selection().fields, [{ id: s.customer, field: "name", key: null }]);
  model.applyImport(review, decisions.selection());
  const now = model.inspect(s.customer);
  assert.deepEqual([now.name, now.documentation], ["Customer", "Theirs"]);
  decisions.setField(c, field(c, "name"), true);
  assert.equal(decisions.any, false, "as if nothing had been decided");
});

test("a view and its drawing are decided together or apart", () => {
  const s = source();
  const { model, review, p, decisions } = planned(s.bytes());
  const own = change(p, s.view);
  const figures = decisions.drawingOf(s.view);
  assert.ok(figures.length > 0 && figures.every((c) => c.object === "figure" || c.object === "connection"));
  assert.equal(canChoose(figures[0], figures[0].fields[0]), false);
  // One figure stands for all of them.
  decisions.set([figures[0]], false);
  assert.deepEqual(decisions.selection(), { ...nothing, drawings: [s.view] });
  assert.deepEqual([decisions.state(own), decisions.stateOf(figures), decisions.stateOf([own, ...figures])], ["on", "off", "some"]);
  // Without its own change as well nothing of the view is left.
  decisions.set([own], false);
  assert.deepEqual(decisions.selection(), { ...nothing, reject: [s.view] });
  // Only the drawing.
  decisions.set(figures, true);
  assert.deepEqual([decisions.state(own), decisions.stateOf(figures)], ["off", "on"]);
  model.applyImport(review, decisions.selection());
  assert.equal(model.renderView(s.view).name, "Main View");
  assert.equal(model.renderView(s.view).nodes.find((n) => n.id === figures[0].id).x, 1);
});

test("a kind is one decision, with exceptions, and views do not take their drawings along", () => {
  const s = source();
  const { p, decisions } = planned(s.bytes());
  const kind = (name) => decisions.kinds().find((k) => k.kind === name);
  const c = change(p, s.customer);
  decisions.setKind("element|changed", false);
  assert.deepEqual(decisions.selection(), { ...nothing, rules: [{ object: "element", change: "changed", field: null }] });
  assert.equal(kind("element|changed").state, "off");
  decisions.set([c], true);
  assert.deepEqual([decisions.selection().accept, decisions.state(c)], [[s.customer], "on"]);
  decisions.setKind("element|changed", true);
  assert.equal(decisions.any, false);

  decisions.setKind("view|changed", false);
  assert.equal(kind("drawing").state, "on");
  const taken = decisions.selection();
  assert.deepEqual([taken.rules, taken.reject, taken.fields.map((f) => f.field)], [[], [], ["name"]]);
  decisions.setKind("drawing", false);
  assert.deepEqual([decisions.selection().rules, decisions.selection().reject], [[{ object: "figure", change: null, field: null }], [s.view]]);
  // Whatever was decided about single objects, the box of the kind sets them all.
  decisions.setKind("drawing", true);
  decisions.setKind("view|changed", true);
  assert.deepEqual(decisions.selection(), nothing);
});

test("a decision holds for the same change and is asked for again when it is another one", () => {
  const s = source();
  const { model, review, p, decisions } = planned(s.bytes());
  const c = change(p, s.customer);
  decisions.set([c], false);
  decisions.set(decisions.drawingOf(s.view), false);
  const before = decisions.signatures();

  // Something else changed: nothing to ask.
  model.rename(idOf(model, "Buyer"), "Purchaser");
  decisions.setPlan(plan(model.planImportAgain(review, review.options ?? { update: true })));
  assert.deepEqual(decisions.asked, []);
  assert.deepEqual(
    decisions.differentFrom(before).map((x) => x.after.name),
    ["Buyer"],
  );

  // The object itself: it stays out, and there is a question.
  model.rename(s.customer, "Consumer");
  const next = plan(model.planImportAgain(review, { update: true }));
  decisions.setPlan(next);
  assert.deepEqual(
    decisions.asked.map((a) => a.id),
    [s.customer],
  );
  assert.deepEqual([decisions.state(change(next, s.customer)), decisions.selection().reject], ["off", [s.customer]]);
  decisions.answer(s.customer, false);
  assert.deepEqual([decisions.asked, decisions.selection().reject], [[], [s.customer]]);
  model.rename(s.customer, "Buyer 2");
  decisions.setPlan(plan(model.planImportAgain(review, { update: true })));
  decisions.answer(s.customer, true);
  assert.deepEqual([decisions.asked, decisions.selection().reject], [[], []]);
  // The drawing was the same all along.
  assert.deepEqual(decisions.selection().drawings, [s.view]);
});

test("a field left out is asked for again only if that field is different", () => {
  const s = source();
  const { model, review, p, decisions } = planned(s.bytes());
  const c = change(p, s.customer);
  decisions.setField(c, field(c, "name"), false);
  model.setDocumentation(s.customer, "Mine");
  decisions.setPlan(plan(model.planImportAgain(review, { update: true })));
  assert.deepEqual(decisions.asked, []);
  model.rename(s.customer, "Consumer");
  decisions.setPlan(plan(model.planImportAgain(review, { update: true })));
  assert.deepEqual(
    decisions.asked.map((a) => a.id),
    [s.customer],
  );
  decisions.answer(s.customer, true);
  assert.deepEqual(decisions.selection(), nothing);
});

test("an exception of a kind that is another change now does not come in unasked", () => {
  const s = source();
  const { model, review, p, decisions } = planned(s.bytes());
  decisions.setKind("element|changed", false);
  decisions.set([change(p, s.customer)], true);
  model.rename(s.customer, "Consumer");
  decisions.setPlan(plan(model.planImportAgain(review, { update: true })));
  assert.deepEqual([decisions.asked.length, decisions.selection().reject], [1, [s.customer]]);
  decisions.answer(s.customer, true);
  assert.deepEqual([decisions.selection().accept, decisions.selection().reject], [[s.customer], []]);
});

test("decisions follow an object that is matched differently, and sleep while it is not in the plan", () => {
  const model = basic();
  const rows = "ID,Type,Name,Documentation,Specialization\nx1,BusinessActor,Customer,New text,\nx2,Node,Elsewhere,,\n";
  const review = model.planImportCsv(rows, undefined, undefined, {});
  const decisions = new ImportDecisions();
  const first = plan(review);
  decisions.setPlan(first);
  decisions.set([change(first, "x1"), change(first, "x2")], false);
  // Matched by name it is no new element any more, but a change of the one that is here.
  const matched = model.planImportAgain(review, { byName: true });
  decisions.setPlan(plan(matched));
  const customer = idOf(model, "Customer");
  assert.deepEqual(
    decisions.asked.map((a) => a.id),
    [customer],
  );
  assert.deepEqual([...decisions.selection().reject].sort(), [customer, "x2"].sort());
  // And back: it is what was decided about.
  decisions.setPlan(plan(model.planImportAgain(matched, {})));
  assert.deepEqual([decisions.asked, [...decisions.selection().reject].sort()], [[], ["x1", "x2"]]);
});

test("a new object can come without a property, but not without its name", () => {
  const model = basic();
  const elements = "ID,Type,Name,Documentation,Specialization\nx1,Node,New,Text,\n";
  const review = model.planImportCsv(elements, undefined, "ID,Key,Value\nx1,a,1\nx1,b,2\n", {});
  const p = plan(review);
  const decisions = new ImportDecisions();
  decisions.setPlan(p);
  const c = change(p, "x1");
  assert.ok(!c.fields.filter((f) => f.field === "name").some((f) => canChoose(c, f)));
  for (const f of c.fields) decisions.setField(c, f, false);
  assert.equal(decisions.state(c), "some", "it still comes in");
  model.applyImport(review, decisions.selection());
  const now = model.inspect("x1");
  assert.deepEqual([now.name, now.documentation ?? "", now.properties], ["New", "", []]);
});
