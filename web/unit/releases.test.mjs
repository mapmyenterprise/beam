// Releases without a browser (story 56): what is kept, what never changes, what a full storage, a newer
// format and another tab do. IndexedDB and the tab itself: e2e/releases.spec.ts.
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { exportName, isTaken, MAX_NAME, MAX_NOTES, nextVersion, RELEASE_FORMAT, Releases, statusOf, titleOf } from "../src/releases.ts";
import { ModelSession } from "../src/session.ts";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const BASIC = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url), "utf8");

/** What the browser keeps, as plain data. */
function memoryStore() {
  const all = new Map();
  const store = {
    fail: null,
    all,
    async list(model) {
      if (store.fail) throw store.fail;
      return [...all.values()].map((x) => structuredClone(x.release)).filter((r) => r.model === model);
    },
    async file(id) {
      return all.get(id)?.file ?? null;
    },
    async add(release, file) {
      if (store.full) throw new DOMException("no room", "QuotaExceededError");
      const same = [...all.values()].some(({ release: r }) => r.model === release.model && r.name === release.name && r.version === release.version);
      if (same) throw new DOMException("not unique", "ConstraintError");
      all.set(release.id, { release: structuredClone(release), file: file.slice() });
    },
    async update(id, change) {
      const found = all.get(id);
      if (found) found.release = structuredClone(change(found.release));
      return !!found;
    },
    async remove(id) {
      all.delete(id);
    },
  };
  return store;
}

function setup() {
  const store = memoryStore();
  let [ids, clock] = [0, 1000];
  return { store, releases: new Releases(store, { newId: () => `r${++ids}`, now: () => (clock += 1000) }) };
}

const from = (over = {}) => ({
  model: "m1",
  modelName: "Shop",
  fileName: "shop.archimate",
  elements: 3,
  relationships: 2,
  views: 1,
  file: new Uint8Array([1, 2, 3]),
  ...over,
});
const what = (name, version = "1.0", over = {}) => ({ name, version, status: "draft", notes: "", ...over });
const problem = (p) => (e) => e.problem === p;

test("a release is kept with its file; the newest comes first, each model has its own", async () => {
  const { releases } = setup();
  const a = await releases.create(what("  Target 2027 ", " 1.0 ", { notes: "Board" }), from());
  await releases.create(what("Target 2027", "1.1"), from());
  await releases.create(what("Target 2027"), from({ model: "m2" }));
  const { releases: list, newer } = await releases.list("m1");
  assert.deepEqual(list.map(titleOf), ["Target 2027 1.1", "Target 2027 1.0"]);
  assert.equal(newer, 0);
  assert.deepEqual(list[1], a);
  assert.equal(a.beamFormat, RELEASE_FORMAT);
  assert.equal(a.size, 3);
  assert.deepEqual([...(await releases.file(a.id))], [1, 2, 3]);
});

test("status and notes change, each status with its date; nothing else does", async () => {
  const { releases } = setup();
  const a = await releases.create(what("A"), from());
  await releases.change(a.id, { status: "approved", notes: "Board, 2 November" });
  await releases.change(a.id, { status: "approved", notes: "Board" });
  await releases.change(a.id, { status: "retired", notes: "Board" });
  const [now] = (await releases.list("m1")).releases;
  assert.equal(statusOf(now), "retired");
  assert.deepEqual(
    now.statuses.map((s) => s.status),
    ["draft", "approved", "retired"],
  );
  assert.ok(now.statuses[0].at < now.statuses[1].at && now.statuses[1].at < now.statuses[2].at);
  assert.deepEqual({ ...now, statuses: a.statuses, notes: a.notes }, a);
});

test("a name and version is there once per model, also when another tab was quicker", async () => {
  const { releases, store } = setup();
  await releases.create(what("Target", "1"), from());
  await assert.rejects(releases.create(what("target ", "1"), from()), problem("exists"));
  await releases.create(what("Target", "2"), from());
  await releases.create(what("Target", "1"), from({ model: "m2" }));
  // The other tab wrote after this one had looked.
  store.list = async () => [];
  await assert.rejects(releases.create(what("Target", "1"), from()), problem("exists"));
  assert.equal(store.all.size, 3);
});

test("a full or blocked storage says so and loses nothing", async () => {
  const { releases, store } = setup();
  const a = await releases.create(what("A"), from());
  store.full = true;
  await assert.rejects(releases.create(what("B"), from()), problem("quota"));
  assert.deepEqual((await releases.list("m1")).releases, [a]);
  store.fail = new DOMException("The operation is insecure.", "SecurityError");
  await assert.rejects(releases.list("m1"), problem("failed"));
});

test("deleted in another tab: said, and not brought back by a change", async () => {
  const { releases, store } = setup();
  const a = await releases.create(what("A"), from());
  await releases.remove(a.id);
  await assert.rejects(releases.file(a.id), problem("gone"));
  await assert.rejects(releases.change(a.id, { status: "approved", notes: "" }), problem("gone"));
  assert.equal(store.all.size, 0);
});

test("releases of a newer Beam are counted, not shown and not touched (COMP-5)", async () => {
  const { releases, store } = setup();
  const a = await releases.create(what("A"), from());
  await store.add({ ...a, id: "new", name: "Later", beamFormat: RELEASE_FORMAT + 1, more: true }, new Uint8Array());
  const { releases: list, newer } = await releases.list("m1");
  assert.deepEqual([list.map((r) => r.id), newer], [["r1"], 1]);
  assert.equal(store.all.get("new").release.more, true);
});

test("names: needed, cut to size, safe as a file name", async () => {
  const { releases } = setup();
  await assert.rejects(releases.create(what("  "), from()));
  const long = await releases.create(what("x".repeat(500), "1", { notes: "n".repeat(MAX_NOTES + 5) }), from());
  assert.equal(long.name.length, MAX_NAME);
  assert.equal(long.notes.length, MAX_NOTES);
  assert.equal(exportName({ fileName: "shop.archimate", name: 'a/../b:"<‮c>', version: "1.0" }), "shop-a_.._b____c_ 1.0.archimate");
  assert.equal(exportName({ fileName: "", name: "A", version: "" }), "model-A.archimate");
  assert.ok(exportName({ fileName: "f".repeat(300), name: "A", version: "1" }).length < 200);
  assert.ok(isTaken([long], "X".repeat(MAX_NAME), " 1"));
});

test("the version offered next", () => {
  for (const [version, next] of [
    ["1.0", "1.1"],
    ["2026", "2027"],
    ["v09", "v10"],
    ["1.9", "1.10"],
    ["", ""],
    ["final", ""],
    ["9".repeat(40), "9".repeat(31) + "1000000000"],
  ])
    assert.equal(nextVersion(version), next, version);
});

test("the open model goes back to a release in one undo step", async () => {
  const { releases } = setup();
  const session = new ModelSession();
  session.open(ArchiModel.fromXml(BASIC, 1n), "basic.archimate");
  const { id } = session.model.summary();
  const a = await releases.create(what("A"), from({ model: id, file: session.model.toBytes() }));
  const element = session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" }).value;
  const later = session.model.toXml();
  const file = await releases.file(a.id);
  const labels = [];
  session.subscribe((c) => labels.push(c.label));
  assert.equal(
    session.change((m) => m.restoreState(file, "Restore Release: A 1.0")),
    true,
  );
  assert.deepEqual(labels, ["Restore Release: A 1.0"]);
  assert.deepEqual(session.model.toBytes(), file);
  assert.equal(
    session.change((m) => m.restoreState(file, "Restore Release: A 1.0")),
    false,
  );
  assert.equal(session.undo(), "Restore Release: A 1.0");
  assert.equal(session.model.toXml(), later);
  assert.ok(session.model.inspect(element));
});
