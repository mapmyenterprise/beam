// Presence in shared models (backlog 19.5) without a browser: what the board makes of the server's
// messages (avatars, outlines, tree dots, pointers, drag previews), and the sender's limit of about
// ten messages a second.
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { PresenceBoard, PresenceSender, NO_PRESENCE } from "../src/collab/presence.ts";

const peer = (session, user, name, color) => ({ session, user, name, color, role: "editor" });
const ME = peer("s1", "u1", "Peter", "#2563eb");
const ANNA = peer("s2", "u2", "Anna", "#e11d48");
const BOB = peer("s3", "u3", "Bob", "#16a34a");
const ANNA_TAB2 = peer("s4", "u2", "Anna", "#e11d48");
const presence = (p) => ({ ...NO_PRESENCE, ...p });

const VIEW = {
  id: "v1",
  nodes: [
    { id: "d-order", element_id: "e-order" },
    { id: "d-customer", element_id: "e-customer" },
    { id: "d-note", element_id: null },
  ],
  connections: [{ id: "c-serves", relationship_id: "r-serves" }],
};

function board() {
  const b = new PresenceBoard();
  let changes = 0;
  b.subscribe(() => changes++);
  b.receive({
    type: "joined",
    you: ME,
    peers: [
      { peer: ME, presence: NO_PRESENCE },
      { peer: ANNA, presence: presence({ view: "v1", selection: ["d-order"], pointer: [40, 50] }) },
    ],
  });
  return { b, changes: () => changes };
}

test("joined, peerJoined, presence and peerLeft keep the list of others; other messages are not presence", () => {
  const { b, changes } = board();
  assert.equal(b.you.session, "s1");
  assert.deepEqual(
    b.others().map((o) => o.peer.name),
    ["Anna"],
    "this connection is not one of the others",
  );
  assert.equal(b.receive({ type: "peerJoined", peer: BOB }), true);
  assert.deepEqual(b.others()[1].presence, NO_PRESENCE);
  b.receive({ type: "presence", session: "s3", presence: presence({ view: "v2" }) });
  assert.equal(b.others()[1].presence.view, "v2");
  b.receive({ type: "peerLeft", session: "s2" });
  assert.deepEqual(
    b.others().map((o) => o.peer.name),
    ["Bob"],
  );
  assert.equal(b.receive({ type: "ack", applied: {} }), false);
  assert.equal(changes(), 4);
  // Presence of a session nobody announced, and leaving twice: no change.
  b.receive({ type: "presence", session: "s9", presence: presence({ view: "v1" }) });
  b.receive({ type: "peerLeft", session: "s2" });
  assert.equal(changes(), 4);
  b.clear();
  assert.equal(b.others().length, 0);
  assert.equal(changes(), 5);
});

test("people: one avatar per person, this user first, with the views of all their tabs", () => {
  const { b } = board();
  b.receive({ type: "peerJoined", peer: ANNA_TAB2 });
  b.receive({ type: "presence", session: "s4", presence: presence({ view: "v2" }) });
  b.receive({ type: "peerJoined", peer: BOB });
  assert.deepEqual(
    b.people().map((p) => [p.peer.name, p.you, p.views]),
    [
      ["Peter", true, []],
      ["Anna", false, ["v1", "v2"]],
      ["Bob", false, []],
    ],
  );
  assert.equal(b.nameOf("u2"), "Anna");
  assert.equal(b.nameOf("u1"), "Peter");
  assert.equal(b.nameOf("u9"), null);
});

test("outlines: figures others selected on the view, and the figures of concepts they selected in the tree", () => {
  const { b } = board();
  b.receive({ type: "peerJoined", peer: BOB });
  b.receive({ type: "presence", session: "s3", presence: presence({ view: "v9", selection: ["e-customer", "r-serves", "d-order"] }) });
  const outlined = b.outlines(VIEW);
  assert.deepEqual(
    [...outlined].map(([id, peers]) => [id, peers.map((p) => p.name)]),
    [
      ["d-order", ["Anna", "Bob"]],
      ["d-customer", ["Bob"]],
      ["c-serves", ["Bob"]],
    ],
  );
});

test("views open: a dot per view with the people on it, each person once", () => {
  const { b } = board();
  b.receive({ type: "peerJoined", peer: ANNA_TAB2 });
  b.receive({ type: "presence", session: "s4", presence: presence({ view: "v1" }) });
  b.receive({ type: "peerJoined", peer: BOB });
  b.receive({ type: "presence", session: "s3", presence: presence({ view: "v2" }) });
  assert.deepEqual(
    [...b.viewsOpen()].map(([v, peers]) => [v, peers.map((p) => p.name)]),
    [
      ["v1", ["Anna"]],
      ["v2", ["Bob"]],
    ],
  );
});

test("pointers and drag previews only on the same view", () => {
  const { b } = board();
  b.receive({ type: "peerJoined", peer: BOB });
  b.receive({ type: "presence", session: "s3", presence: presence({ view: "v2", pointer: [1, 2], dragging: { ids: ["x"], dx: 5, dy: 6 } }) });
  assert.deepEqual(
    b.pointers("v1").map((p) => [p.peer.name, p.x, p.y]),
    [["Anna", 40, 50]],
  );
  assert.deepEqual(b.dragging("v1"), []);
  assert.deepEqual(
    b.dragging("v2").map((d) => [d.peer.name, d.ids, d.dx, d.dy]),
    [["Bob", ["x"], 5, 6]],
  );
});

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

test("the sender sends at most ten times a second, the newest state last, and nothing twice", () => {
  const timers = manualTimers();
  const sent = [];
  const sender = new PresenceSender((p) => (sent.push(p), true), timers);
  sender.update({ view: "v1" });
  assert.equal(sent.length, 1, "the first change goes out at once");
  for (let x = 0; x < 60; x++) {
    sender.update({ pointer: [x, x] });
    timers.advance(2);
  }
  // 120 ms of pointer moves: one message at 100 ms, the rest waits for the next slot at 200 ms.
  assert.equal(sent.length, 2);
  assert.deepEqual(sent[1].pointer, [49, 49]);
  timers.advance(100);
  assert.equal(sent.length, 3);
  assert.deepEqual(sent[2].pointer, [59, 59], "the trailing message has the newest state");
  sender.update({ pointer: [59, 59] });
  timers.advance(500);
  assert.equal(sent.length, 3, "an unchanged state is not sent again");
  // A second of steady moves: about ten messages.
  const before = sent.length;
  for (let ms = 0; ms < 1000; ms += 10) {
    sender.update({ pointer: [ms, 0] });
    timers.advance(10);
  }
  assert.ok(sent.length - before <= 11, `${sent.length - before} messages in a second`);
});

test("offline the state is kept and goes out again after a reconnect", () => {
  const timers = manualTimers();
  const sent = [];
  let online = false;
  const sender = new PresenceSender((p) => online && (sent.push(p), true), timers);
  sender.update({ view: "v1", selection: ["d1"] });
  assert.equal(sent.length, 0);
  online = true;
  timers.advance(200);
  sender.resend();
  assert.deepEqual(sent, [presence({ view: "v1", selection: ["d1"] })]);
  // The server forgot it (a new connection): the same state is sent again.
  timers.advance(200);
  sender.resend();
  assert.equal(sent.length, 2);
  sender.update({ selection: [] });
  sender.stop();
  timers.advance(500);
  assert.equal(sent.length, 2, "stopped: the trailing message is dropped");
});
