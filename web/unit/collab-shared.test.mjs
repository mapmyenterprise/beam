// A shared model in a window (backlog 19.3) without a browser: the link, the core's sync client
// (a scripted stand-in for the WASM model) and the real ModelSession put together. What the core
// does with the messages (rebase, notices) is tested in Rust (crates/archimate-core/tests/sync_*.rs).
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { Connection } from "../src/collab/connection.ts";
import { PresenceBoard } from "../src/collab/presence.ts";
import { SharedSession } from "../src/collab/shared.ts";
import { ModelSession } from "../src/session.ts";

function manualTimers() {
  let now = 0;
  let next = 1;
  const due = new Map();
  return {
    now: () => now,
    setTimeout(f, ms) {
      due.set(next, { at: now + ms, f });
      return next++;
    },
    clearTimeout(id) {
      due.delete(id);
    },
    advance(ms) {
      now += ms;
      for (const [id, t] of [...due]) {
        if (t.at <= now) {
          due.delete(id);
          t.f();
        }
      }
    },
  };
}

function fakeSockets() {
  const all = [];
  const open = () => {
    const s = {
      sent: [],
      closed: null,
      send: (data) => s.sent.push(JSON.parse(data)),
      close: (code) => (s.closed = code),
      accept: () => s.onopen?.({}),
      deliver: (msg) => s.onmessage?.({ data: JSON.stringify(msg) }),
      drop: () => s.onclose?.({ code: 1006, reason: "" }),
    };
    all.push(s);
    return s;
  };
  return { all, open, last: () => all[all.length - 1] };
}

const state = (status, pending = 0, version = 3) => ({ status, version, pending });
const report = (extra = {}) => ({ change: null, reload: false, send: [], notices: [], status: state("synced"), ...extra });

/**
 * Stands in for the WASM model with its sync client: records the calls, answers each
 * `syncReceive` / `syncFlush` with the next scripted report.
 */
function fakeCore() {
  const core = {
    calls: [],
    receives: [],
    flushes: [],
    freed: false,
    isShared: () => true,
    syncJoin: (model) => (core.calls.push(["join", model]), JSON.stringify({ type: "join", model, protocol: 1, version: null })),
    syncDisconnected: () => core.calls.push(["disconnected"]),
    syncReceive: (text) => {
      core.calls.push(["receive", JSON.parse(text).type]);
      return core.receives.shift() ?? report();
    },
    syncFlush: () => {
      core.calls.push(["flush"]);
      return core.flushes.shift() ?? report();
    },
    // The part of ArchiModel the session and the controller use.
    version: () => core.v,
    v: 0,
    imagePaths: () => [],
    changesSince: () => [],
    summary: () => ({ name: "Shop" }),
    markSaved() {},
    free() {
      core.freed = true;
    },
    execute(command) {
      core.calls.push(["execute", command.type]);
      core.v++;
      return "id-new";
    },
    undo: () => (core.calls.push(["undo"]), "Move"),
    redo: () => undefined,
  };
  return core;
}

function setup({ sync = true } = {}) {
  const timers = manualTimers();
  const sockets = fakeSockets();
  const link = new Connection({ url: "ws://beam.test/api/models/m-1/ws", socket: sockets.open, timers, random: () => 0.5, warn: () => {} });
  const session = new ModelSession();
  const changes = [];
  session.subscribe((c) => changes.push(c));
  const board = new PresenceBoard();
  const core = fakeCore();
  const notices = [];
  let changed = 0;
  const shared = new SharedSession({
    model: "m-1",
    link,
    session,
    board,
    placeholder: () => (sync ? core : null),
    fromSnapshot: () => core,
    fileName: (m) => `${m.summary().name}.archimate`,
    notice: (n) => notices.push(n),
    changed: () => changed++,
  });
  return { timers, sockets, link, session, changes, board, core, shared, notices, changed: () => changed };
}

const PEER = { session: "s-1", user: "u-1", name: "Anna", color: "#e11d48", role: "editor" };
const ME = { session: "s-0", user: "u-0", name: "Peter", color: "#2563eb", role: "owner" };

test("the core joins; its first snapshot opens the model in the session", () => {
  const { sockets, shared, session, changes, core } = setup();
  shared.start();
  sockets.last().accept();
  assert.deepEqual(sockets.last().sent, [{ type: "join", model: "m-1", protocol: 1, version: null }], "the core's join, sent as it is");
  assert.equal(shared.state.status, "joining");
  sockets.last().deliver({ type: "joined", you: ME, peers: [] });
  assert.equal(shared.role, "owner");
  assert.equal(session.model, null, "nothing to show before the model arrived");
  core.receives.push(report({ reload: true }));
  sockets.last().deliver({ type: "snapshot", version: 3, file: "eA==" });
  assert.equal(session.model, core);
  assert.equal(session.fileName, "Shop.archimate");
  assert.equal(session.following, true);
  assert.equal(changes[0].kind, "open");
  assert.equal(shared.opened, true);
  assert.equal(shared.joined, true);
  assert.deepEqual(
    core.calls.filter((c) => c[0] === "receive").map((c) => c[1]),
    ["joined", "snapshot"],
  );
});

test("a local edit goes to the server as the core says; its notices and changes reach the UI", () => {
  const { sockets, shared, session, changes, core, notices } = setup();
  shared.start();
  sockets.last().accept();
  core.receives.push(report({ reload: true }));
  sockets.last().deliver({ type: "snapshot", version: 3, file: "eA==" });

  const submit = { type: "submit", tx: "tx-1", base: 3, command: { type: "rename", id: "e1", name: "Order" }, ids: 7 };
  core.flushes.push(report({ send: [JSON.stringify(submit)], status: state("syncing", 1) }));
  assert.equal(session.dispatch({ type: "rename", id: "e1", name: "Order" }).ok, true);
  assert.deepEqual(sockets.last().sent.at(-1), submit);
  assert.equal(shared.state.pending, 1);

  // Someone else deleted the element: the rebase drops the rename and tells why.
  const dropped = { kind: "discarded", tx: "tx-1", label: "Rename", error: { error: "not-found", id: "e1" }, subject: "Order", by: "u-1" };
  core.receives.push(
    report({ change: { seq: 4, kind: "do", label: "Delete from Model", touched: ["e1"] }, notices: [dropped], status: state("synced", 0, 4) }),
  );
  sockets.last().deliver({ type: "applied", applied: { version: 4, tx: "tx-9", author: "u-1", time: 0, label: "Delete from Model", ops: [] } });
  assert.deepEqual(notices, [dropped]);
  assert.deepEqual(changes.at(-1), { kind: "do", version: 4, label: "Delete from Model", touched: ["e1"] });
  assert.equal(session.version, 4);
  assert.equal(shared.state.pending, 0);
});

test("undo in a shared model asks the core even when it skipped, so the notice comes", () => {
  const { sockets, shared, session, core, notices } = setup();
  shared.start();
  sockets.last().accept();
  core.receives.push(report({ reload: true }));
  sockets.last().deliver({ type: "snapshot", version: 3, file: "eA==" });
  core.undo = () => (core.calls.push(["undo"]), undefined);
  const skipped = { kind: "undoSkipped", tx: "tx-1", label: "Move", error: { error: "not-found", id: "d1" }, subject: "Order", by: "u-1" };
  core.flushes.push(report({ notices: [skipped] }));
  assert.equal(session.undo(), undefined);
  assert.deepEqual(core.calls.slice(-2), [["undo"], ["flush"]]);
  assert.deepEqual(notices, [skipped]);
});

test("presence stays out of the core; a lost link tells the core and clears the others", () => {
  const { sockets, shared, board, core } = setup();
  shared.start();
  sockets.last().accept();
  core.receives.push(report({ reload: true }));
  sockets.last().deliver({ type: "snapshot", version: 3, file: "eA==" });
  sockets.last().deliver({ type: "peerJoined", peer: PEER });
  sockets.last().deliver({ type: "presence", session: "s-1", presence: { view: "v1", selection: [], pointer: null, dragging: null } });
  assert.equal(board.others().length, 1);
  assert.deepEqual(
    core.calls.filter((c) => c[0] === "receive").map((c) => c[1]),
    ["snapshot"],
  );
  sockets.last().drop();
  assert.equal(shared.state.status, "offline");
  assert.equal(board.others().length, 0);
  assert.deepEqual(core.calls.at(-1), ["disconnected"]);
});

test("when the core lost track of the server it reconnects at once with a new join", () => {
  const { sockets, shared, timers, core } = setup();
  shared.start();
  sockets.last().accept();
  core.receives.push(report({ reload: true }));
  sockets.last().deliver({ type: "snapshot", version: 3, file: "eA==" });
  core.receives.push(report({ status: state("resync") }));
  sockets.last().deliver({ type: "applied", applied: { version: 9, tx: "tx-9", author: "u-1", time: 0, label: "Move", ops: [] } });
  assert.equal(sockets.last().closed, 4000);
  timers.advance(1000);
  assert.equal(sockets.all.length, 2);
  sockets.last().accept();
  assert.equal(sockets.last().sent[0].type, "join");
});

test("after a lost link it joins once, also when the server's answer starts the backoff over", () => {
  const { sockets, shared, timers, core } = setup();
  shared.start();
  sockets.last().accept();
  core.receives.push(report({ reload: true }));
  sockets.last().deliver({ type: "snapshot", version: 3, file: "eA==" });
  sockets.last().drop();
  timers.advance(1000);
  sockets.last().accept();
  assert.equal(shared.link.attempt, 1);
  sockets.last().deliver({ type: "catchup", version: 3, applied: [] });
  assert.equal(shared.link.attempt, 0);
  assert.equal(shared.state.status, "synced");
  assert.deepEqual(
    sockets.last().sent.map((m) => m.type),
    ["join"],
  );
});

test("closing frees a placeholder that never opened, and stops listening", () => {
  const { sockets, shared, core } = setup();
  shared.start();
  sockets.last().accept();
  shared.close();
  assert.equal(core.freed, true);
  assert.equal(sockets.last().closed, 1000);
});

test("without the core's sync client the model comes from the snapshot and edits stay here", () => {
  const { sockets, shared, session, core } = setup({ sync: false });
  shared.start();
  sockets.last().accept();
  assert.deepEqual(sockets.last().sent, [{ type: "join", model: "m-1", protocol: 1, version: null }]);
  sockets.last().deliver({ type: "snapshot", version: 5, file: "eA==", mark: "tx-5@1" });
  assert.equal(session.model, core);
  assert.equal(session.following, false);
  assert.equal(shared.state.version, 5);
  session.dispatch({ type: "rename", id: "e1", name: "x" });
  assert.equal(
    core.calls.some((c) => c[0] === "flush"),
    false,
  );
  // A reconnect joins at the version it has.
  sockets.last().drop();
  shared.start();
  sockets.last().accept();
  assert.deepEqual(sockets.last().sent[0], { type: "join", model: "m-1", protocol: 1, version: 5, mark: "tx-5@1" });
});
