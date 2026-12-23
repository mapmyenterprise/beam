// The WebSocket transport of shared models (backlog 19.3) with a fake socket and a manual clock:
// messages both ways, reconnect with backoff, refusal, closing on purpose.
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { Connection, backoff } from "../src/collab/connection.ts";

/** A clock and timers that only move when the test says so. */
function manualTimers() {
  let now = 1000;
  let next = 1;
  const due = new Map();
  return {
    now: () => now,
    setTimeout(f, ms) {
      const id = next++;
      due.set(id, { at: now + ms, f });
      return id;
    },
    clearTimeout(id) {
      due.delete(id);
    },
    pending: () => due.size,
    advance(ms) {
      now += ms;
      for (const [id, t] of [...due].sort((a, b) => a[1].at - b[1].at)) {
        if (t.at <= now) {
          due.delete(id);
          t.f();
        }
      }
    },
  };
}

/** Sockets the connection opened; the test plays the server on them. */
function fakeSockets() {
  const all = [];
  const open = (url) => {
    const s = {
      url,
      sent: [],
      closed: null,
      onopen: null,
      onmessage: null,
      onclose: null,
      onerror: null,
      send(data) {
        s.sent.push(JSON.parse(data));
      },
      close(code, reason) {
        s.closed = { code, reason };
      },
      // The server side:
      accept: () => s.onopen?.({}),
      deliver: (msg) => s.onmessage?.({ data: typeof msg === "string" ? msg : JSON.stringify(msg) }),
      drop: () => {
        s.onerror?.({});
        s.onclose?.({ code: 1006, reason: "" });
      },
    };
    all.push(s);
    return s;
  };
  return { all, open, last: () => all[all.length - 1] };
}

function connection(extra = {}) {
  const timers = manualTimers();
  const sockets = fakeSockets();
  const warnings = [];
  const conn = new Connection({
    url: "ws://beam.test/api/models/m1/ws",
    socket: sockets.open,
    timers,
    random: () => 0.5,
    warn: (m) => warnings.push(m),
    ...extra,
  });
  const states = [];
  conn.onStatus((s) => states.push(s.state));
  const received = [];
  conn.onMessage((m) => received.push(m));
  return { conn, timers, sockets, states, received, warnings };
}

test("messages go out as JSON once open and come in typed; nothing is sent before", () => {
  const { conn, sockets, states, received } = connection();
  conn.connect();
  assert.equal(sockets.last().url, "ws://beam.test/api/models/m1/ws");
  assert.equal(conn.send({ type: "presence", presence: { view: null, selection: [], pointer: null, dragging: null } }), false);
  sockets.last().accept();
  assert.equal(conn.isOpen, true);
  assert.equal(conn.send({ type: "join", model: "m1", protocol: 1, version: null }), true);
  assert.deepEqual(sockets.last().sent, [{ type: "join", model: "m1", protocol: 1, version: null }]);
  sockets.last().deliver({ type: "snapshot", version: 3, file: "PHg+" });
  assert.deepEqual(received, [{ type: "snapshot", version: 3, file: "PHg+" }]);
  assert.deepEqual(states, ["connecting", "open"]);
});

test("a lost link is tried again with growing delays, and the count starts over once the server answers", () => {
  const { conn, timers, sockets, states } = connection();
  conn.connect();
  sockets.last().accept();
  sockets.last().drop();
  assert.equal(conn.status.state, "waiting");
  assert.equal(conn.status.attempt, 1);
  assert.equal(conn.status.wasOpen, true);
  // random 0.5 → three quarters of the full delay: 375, 750, 1500 ms.
  assert.equal(conn.status.retryAt, timers.now() + 375);
  timers.advance(374);
  assert.equal(sockets.all.length, 1, "no try before the delay");
  timers.advance(1);
  assert.equal(sockets.all.length, 2);
  sockets.last().drop();
  assert.equal(conn.status.retryAt, timers.now() + 750);
  timers.advance(750);
  sockets.last().drop();
  assert.equal(conn.status.attempt, 3);
  assert.equal(conn.status.retryAt, timers.now() + 1500);
  timers.advance(1500);
  sockets.last().accept();
  // Open is not enough: a server that drops every connection at once is still asked less often.
  assert.equal(conn.status.attempt, 3);
  conn.healthy();
  assert.equal(conn.status.attempt, 0);
  assert.deepEqual(states, ["connecting", "open", "waiting", "connecting", "waiting", "connecting", "waiting", "connecting", "open", "open"]);
});

test("a server that accepts and drops at once is asked less and less often", () => {
  const { conn, timers, sockets } = connection();
  conn.connect();
  const delays = [];
  for (let i = 0; i < 4; i++) {
    sockets.last().accept();
    sockets.last().drop();
    delays.push(conn.status.retryAt - timers.now());
    timers.advance(delays[i]);
  }
  assert.deepEqual(delays, [375, 750, 1500, 3000]);
});

test("the backoff doubles up to its cap and keeps a jitter of half", () => {
  assert.equal(backoff(1, 0), 250);
  assert.equal(backoff(1, 0.999), 500);
  assert.equal(backoff(4, 0), 2000);
  assert.equal(backoff(20, 0), 15000);
  assert.equal(backoff(20, 0.999), 29985);
});

test("retry now skips the wait; an online browser does not wait for the backoff", () => {
  const { conn, timers, sockets } = connection();
  conn.connect();
  sockets.last().drop();
  assert.equal(conn.status.state, "waiting");
  conn.retryNow();
  assert.equal(conn.status.state, "connecting");
  assert.equal(timers.pending(), 0, "the scheduled try is cancelled");
  assert.equal(sockets.all.length, 2);
});

test("a refusal stops the tries and keeps the reason", () => {
  const { conn, timers, sockets, received } = connection();
  conn.connect();
  sockets.last().accept();
  sockets.last().deliver({ type: "refused", reason: "no-access" });
  sockets.last().drop();
  assert.equal(conn.status.state, "refused");
  assert.equal(conn.status.reason, "no-access");
  assert.equal(received.length, 1);
  assert.equal(timers.pending(), 0);
});

test("a refusal that may pass (the server shuts down, a rate limit) is tried again", () => {
  for (const reason of ["shutdown", "rate-limit", "timeout", "unavailable", "storage"]) {
    const { conn, timers, sockets } = connection();
    conn.connect();
    sockets.last().accept();
    sockets.last().deliver({ type: "refused", reason });
    sockets.last().drop();
    assert.equal(conn.status.state, "waiting", reason);
    timers.advance(conn.status.retryAt - timers.now());
    assert.equal(sockets.all.length, 2, reason);
  }
});

test("closing on purpose closes the socket and never tries again", () => {
  const { conn, timers, sockets, states } = connection();
  conn.connect();
  sockets.last().accept();
  conn.close();
  assert.deepEqual(sockets.last().closed, { code: 1000, reason: "closed" });
  sockets.last().drop();
  assert.equal(conn.status.state, "closed");
  assert.equal(timers.pending(), 0);
  assert.deepEqual(states, ["connecting", "open", "closed"]);
  // Closing while waiting cancels the try.
  conn.connect();
  sockets.last().drop();
  conn.close();
  assert.equal(timers.pending(), 0);
});

test("unreadable messages are reported and skipped; a socket that cannot be made counts as a failed try", () => {
  const { conn, sockets, received, warnings } = connection();
  conn.connect();
  sockets.last().accept();
  sockets.last().deliver("not json");
  sockets.last().deliver(JSON.stringify({ no: "type" }));
  assert.equal(received.length, 0);
  assert.equal(warnings.length, 2);

  const failing = connection({
    socket: () => {
      throw new Error("blocked");
    },
  });
  failing.conn.connect();
  assert.equal(failing.conn.status.state, "waiting");
  assert.equal(failing.warnings.length, 1);
});

test("events of an old socket are ignored after a new one was opened", () => {
  const { conn, sockets, received } = connection();
  conn.connect();
  const first = sockets.last();
  first.drop();
  conn.retryNow();
  const second = sockets.last();
  first.deliver({ type: "peerLeft", session: "s1" });
  first.accept();
  assert.equal(received.length, 0);
  assert.equal(conn.status.state, "connecting");
  second.accept();
  assert.equal(conn.status.state, "open");
});
