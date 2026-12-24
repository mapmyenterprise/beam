// ModelSession without a browser (backlog 48; first unit test of the web side, 79): Node's own test
// runner, the WASM package loaded with initSync, session.ts run with Node's type stripping.
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { ModelSession } from "../src/session.ts";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const BASIC = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url), "utf8");

function opened() {
  const session = new ModelSession();
  const seen = [];
  session.subscribe((change) => seen.push(change));
  session.open(ArchiModel.fromXml(BASIC, 1n), "basic.archimate");
  return { session, seen };
}

test("every change reaches the listeners once, in order, with its kind, label and touched ids", () => {
  const { session, seen } = opened();
  const goal = session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" }).value;
  session.dispatch({ type: "rename", id: goal, name: "Grow more" });
  session.undo();
  session.redo();
  const { id } = session.model.summary();
  const copy = ArchiModel.fromXml(session.model.toXml(), 2n);
  copy.rename(id, "After a script");
  session.change((m) => m.applyChanges(copy.changes(), "Script", id));
  assert.deepEqual(
    seen.map((c) => [c.kind, c.label, c.version]),
    [
      ["open", "basic.archimate", 0],
      ["do", "New Goal", 1],
      ["do", "Rename", 2],
      ["undo", "Rename", 3],
      ["redo", "Rename", 4],
      ["replace", "Script", 5],
    ],
  );
  assert.deepEqual(seen[2].touched, [goal]);
  assert.deepEqual(seen[5].touched, [session.model.summary().id], "a script run reports what it changed: the model's name");
  assert.equal(session.version, 5);
});

test("a restore from the history is an ordinary command, logged with the version it sets back", () => {
  const { session, seen } = opened();
  const goal = session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" }).value;
  session.dispatch({ type: "rename", id: goal, name: "Grow more" });
  const [rename] = session.model.objectHistory(goal);
  const restore = { type: "restore", reverts: 2, command: { type: "rename", id: goal, name: "Grow" } };
  assert.deepEqual(rename.changes[0].restore, restore);
  assert.equal(rename.changes[0].later, 0);
  assert.equal(session.dispatch(restore).ok, true);
  assert.deepEqual(seen.at(-1), { kind: "do", version: 3, label: "Restore Name", touched: [goal], rows: [goal], rules: false, keys: false, texts: true });
  const log = JSON.parse(session.model.exportLog());
  assert.equal(log.transactions[2].restores, 2);
  assert.equal(log.transactions[1].restores, undefined, "written only where set");
  const [restored, renamed] = session.model.objectHistory(goal);
  assert.equal(restored.restores, 2);
  assert.equal(renamed.changes[0].restoredIn, 3);
  assert.deepEqual(session.dispatch({ ...restore, reverts: 9 }), {
    ok: false,
    error: { error: "invalid-restore", reason: "version 9 is not in the past" },
  });
  assert.equal(session.dispatch({ ...restore, command: restore }).error.reason, "a restore inside a restore");
});

test("a refused command gives the core's typed error and tells nobody", () => {
  const { session, seen } = opened();
  assert.deepEqual(session.dispatch({ type: "rename", id: "no-such-id", name: "x" }), { ok: false, error: { error: "not-found", id: "no-such-id" } });
  const invalid = session.dispatch({ type: "noSuchCommand" });
  assert.equal(invalid.ok, false);
  assert.equal(invalid.error.error, "invalid-command");
  assert.equal(session.undo(), undefined);
  assert.equal(seen.length, 1);
});

test("a panic in the core stops editing and tells the listeners once", () => {
  const panic = () => {
    throw new WebAssembly.RuntimeError("unreachable");
  };
  // Stands in for the WASM model: every change panics, as a Rust panic surfaces in JavaScript.
  const fake = { version: () => 0, imagePaths: () => [], changesSince: () => [], free() {}, execute: panic, undo: panic, redo: panic, importCsv: panic };
  const session = new ModelSession();
  const seen = [];
  session.subscribe((c) => seen.push(c));
  session.open(fake, "x.archimate");
  assert.deepEqual(session.dispatch({ type: "rename", id: "a", name: "b" }), { ok: false, error: { error: "broken", message: "unreachable" } });
  assert.equal(session.broken, "unreachable");
  assert.equal(session.undo(), undefined);
  assert.throws(() => session.change((m) => m.importCsv()), /unreachable/);
  assert.equal(session.dispatch({ type: "rename", id: "a", name: "b" }).error.error, "broken");
  assert.deepEqual(
    seen.map((c) => c.kind),
    ["open", "broken"],
  );
});

test("opening another model frees the old one and starts at its version", () => {
  const { session, seen } = opened();
  const first = session.model;
  session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" });
  session.open(ArchiModel.newModel("Fresh", 2n), "fresh.archimate");
  assert.notEqual(session.model, first);
  assert.equal(session.fileName, "fresh.archimate");
  assert.equal(session.version, 0);
  assert.deepEqual(
    seen.map((c) => c.kind),
    ["open", "do", "open"],
  );
});
