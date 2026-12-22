// Autosave without a browser (backlog 52): the working copy in a store in memory, restored into
// another session as after a reload. IndexedDB, Web Locks and the UI: e2e/autosave.spec.ts.
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";
import { ModelSession } from "../src/session.ts";
import { Autosave, unsaved } from "../src/autosave.ts";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const BASIC = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url), "utf8");

/** What the browser keeps, as plain data (a reload keeps nothing else). */
function memoryStore() {
  const copies = new Map();
  const store = {
    writes: 0,
    fail: null,
    async list() {
      return [...copies.values()].map((c) => structuredClone(c.meta));
    },
    async read(id) {
      const c = copies.get(id);
      if (!c) return null;
      const journal = [...c.journal.entries()].sort(([a], [b]) => a - b);
      return structuredClone({ meta: c.meta, base: c.base, journal: journal.map(([, json]) => json) });
    },
    async write(meta, change) {
      if (store.fail) throw store.fail;
      store.writes++;
      const c = copies.get(meta.id) ?? { journal: new Map() };
      c.meta = structuredClone(meta);
      if (change.base) c.base = change.base.slice();
      for (const e of change.journal ?? []) c.journal.set(e.seq, e.json);
      copies.set(meta.id, c);
    },
    async remove(id) {
      copies.delete(id);
    },
    journalLength: (id) => copies.get(id).journal.size,
    baseVersion: (id) => copies.get(id).meta.baseVersion,
  };
  return store;
}

/** Locks shared by the "tabs" of one test. */
function sharedLocks() {
  const held = new Set();
  return () => {
    const mine = new Set();
    return {
      async acquire(id) {
        if (held.has(id) && !mine.has(id)) return false;
        held.add(id);
        mine.add(id);
        return true;
      },
      release(id) {
        if (mine.delete(id)) held.delete(id);
      },
      async held() {
        return new Set(held);
      },
    };
  };
}

let ids = 0;
/** A "tab": a session with its autosave. */
function tab(store, locks, now = () => Date.now()) {
  const session = new ModelSession();
  const errors = [];
  const autosave = new Autosave(session, {
    store,
    locks: locks(),
    restore: (base, baseVersion, log, saved, seed) => ArchiModel.restore(base, baseVersion, log, saved ?? undefined, seed),
    seed: () => BigInt(++ids),
    newId: () => `copy-${++ids}`,
    now,
    tabs: () => null,
    failed: (e) => errors.push(e),
  });
  return { session, autosave, errors };
}

function opened(store, locks, now) {
  const t = tab(store, locks, now);
  t.session.open(ArchiModel.fromXml(BASIC, 1n), "basic.archimate");
  return t;
}

const state = (session) => ({ xml: session.model.toXml(), history: session.model.history(), version: session.version });

test("a working copy comes back after a reload: model, version, undo and redo", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  const goal = a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" }).value;
  a.session.dispatch({ type: "rename", id: goal, name: "Grow more" });
  a.session.undo();
  await a.autosave.flush();
  const id = a.autosave.copyId;
  // The reloaded page: the old one (and its lock) is gone.
  const b = tab(store, () => ({ ...locks(), acquire: async () => true }));
  assert.equal(await b.autosave.open(id), "ok");
  assert.deepEqual(state(b.session), state(a.session));
  assert.equal(b.session.fileName, "basic.archimate");
  assert.equal(b.autosave.copyId, id, "the restored copy is written on, not a new one");
  assert.equal(b.session.redo(), "Rename");
  assert.equal(a.session.redo(), "Rename");
  assert.deepEqual(state(b.session), state(a.session));
  assert.equal(b.session.undo(), "Rename");
  assert.equal(b.session.undo(), "New Goal");
});

test("changes made before the first write keep their undo steps", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" });
  await a.autosave.flush();
  const b = tab(store, () => ({ ...locks(), acquire: async () => true }));
  await b.autosave.open(a.autosave.copyId);
  assert.equal(b.session.undo(), "New Goal");
});

test("a long session gets a new base; the restored model and its history are the same", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  const goal = a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" }).value;
  for (let i = 0; i < 520; i++) {
    a.session.dispatch({ type: "rename", id: goal, name: `Grow ${i}` });
    if (i % 100 === 0) await a.autosave.flush();
  }
  await a.autosave.flush();
  const id = a.autosave.copyId;
  assert.ok(store.baseVersion(id) > 500, `base at ${store.baseVersion(id)}`);
  assert.equal(store.journalLength(id), a.session.version, "the journal keeps every transaction");
  const b = tab(store, () => ({ ...locks(), acquire: async () => true }));
  await b.autosave.open(id);
  assert.equal(b.session.model.toXml(), a.session.model.toXml());
  assert.equal(b.session.version, a.session.version);
  assert.deepEqual(b.session.model.objectHistory(goal), a.session.model.objectHistory(goal), "the history from before the base too");
  assert.equal(b.session.model.objectHistory(goal).length, 521);
});

test("whether the model is saved comes back too", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  const goal = a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" }).value;
  a.session.markSaved();
  a.autosave.noteSaved();
  a.session.dispatch({ type: "rename", id: goal, name: "Grow more" });
  await a.autosave.flush();
  const [entry] = await a.autosave.library();
  assert.ok(unsaved(entry.meta));
  const b = tab(store, () => ({ ...locks(), acquire: async () => true }));
  await b.autosave.open(a.autosave.copyId);
  assert.equal(b.session.model.history().dirty, true);
  b.session.undo();
  assert.equal(b.session.model.history().dirty, false, "undo back to the saved state");
});

test("a copy another tab has open does not open, and the library says so", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  await a.autosave.flush();
  const b = tab(store, locks);
  assert.equal(await b.autosave.open(a.autosave.copyId), "locked");
  assert.equal(b.session.model, null);
  const [entry] = await b.autosave.library();
  assert.deepEqual([entry.current, entry.elsewhere], [false, true]);
  assert.equal(await b.autosave.discard(entry.meta.id), false, "another tab's copy is not removed");
});

test("a full storage stops autosave and says so; nothing is written after it", async () => {
  const store = memoryStore();
  const a = opened(store, sharedLocks());
  await a.autosave.flush();
  store.fail = new DOMException("The quota has been exceeded.", "QuotaExceededError");
  a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" });
  await a.autosave.flush();
  assert.deepEqual(
    a.errors.map((e) => e.kind),
    ["quota"],
  );
  assert.ok(a.autosave.stopped);
  store.fail = null;
  const writes = store.writes;
  a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow more" });
  await a.autosave.flush();
  assert.equal(store.writes, writes);
  assert.ok(a.session.model.toXml().includes("Grow more"), "the model itself is untouched and can still be saved");
});

test("the library keeps unsaved copies and the newest clean copy of a file", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Unsaved" });
  await a.autosave.flush();
  const unsavedId = a.autosave.copyId;
  for (let i = 0; i < 3; i++) {
    a.session.open(ArchiModel.fromXml(BASIC, 1n), "basic.archimate");
    await a.autosave.flush();
  }
  const entries = await a.autosave.library();
  assert.deepEqual(
    entries.map((e) => [e.meta.fileName, unsaved(e.meta), e.current]),
    [
      ["basic.archimate", false, true],
      ["basic.archimate", true, false],
    ],
  );
  assert.equal(entries[1].meta.id, unsavedId);
});

test("the open copy counts as the newest of its file when the clock does not tell them apart", async () => {
  const store = memoryStore();
  // A coarse clock (Windows): every copy has the same time, so the list order is not by age.
  const a = opened(store, sharedLocks(), () => 1000);
  await a.autosave.flush();
  for (let i = 0; i < 3; i++) {
    a.session.open(ArchiModel.fromXml(BASIC, 1n), "basic.archimate");
    await a.autosave.flush();
  }
  const entries = await a.autosave.library();
  assert.deepEqual(
    entries.map((e) => e.current),
    [true],
    "only the open copy is kept",
  );
});

test("after a panic in the core the copy keeps the state before it (REL-3)", async () => {
  const store = memoryStore();
  const locks = sharedLocks();
  const a = opened(store, locks);
  a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Grow" });
  await a.autosave.flush();
  const writes = store.writes;
  // A Rust panic surfaces in JavaScript as a WebAssembly.RuntimeError.
  a.session.model.execute = () => {
    throw new WebAssembly.RuntimeError("unreachable");
  };
  assert.equal(a.session.dispatch({ type: "createConcept", kind: "Goal", name: "Lost" }).ok, false);
  assert.ok(a.session.broken);
  await a.autosave.flush();
  assert.equal(store.writes, writes, "nothing is written after the failure");
  // The reload the error dialog offers opens the copy.
  const b = tab(store, () => ({ ...locks(), acquire: async () => true }));
  assert.equal(await b.autosave.open(a.autosave.copyId), "ok");
  assert.equal(b.session.version, 1);
  assert.equal(b.session.undo(), "New Goal");
});
