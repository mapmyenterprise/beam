// The status indicator and the notices of shared models (backlog 19.3) without a browser.
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { describeStatus, sharedTitle, actionPhrase, discardedNotice, rejectedNotice, undoSkippedNotice } from "../src/collab/status.ts";

/** English, with the parameters filled in, as t() does. */
const t = (text, params) => (params ? text.replace(/\{(\w+)\}/g, (m, k) => (k in params ? String(params[k]) : m)) : text);
const link = (state, extra = {}) => ({ state, attempt: 0, retryAt: null, reason: null, wasOpen: true, ...extra });
const state = (l, extra = {}) => ({ link: l, joined: true, pending: 0, role: "editor", ...extra });

test("synced, syncing and the changes waiting", () => {
  assert.deepEqual(describeStatus(state(link("open")), t, 0), { tone: "ok", text: "Synced", title: "All changes are on the server.", retry: false });
  const syncing = describeStatus(state(link("open"), { pending: 2 }), t, 0);
  assert.equal(syncing.tone, "busy");
  assert.equal(syncing.text, "Syncing…");
  assert.equal(syncing.title, "2 changes waiting for the server.");
  assert.equal(describeStatus(state(link("open"), { joined: false }), t, 0).text, "Syncing…");
  assert.match(describeStatus(state(link("open"), { role: "viewer" }), t, 0).title, /view this model but not change it/);
});

test("offline: the changes waiting and when the next try is", () => {
  const offline = describeStatus(state(link("waiting", { retryAt: 5200, attempt: 2 }), { pending: 1 }), t, 1000);
  assert.equal(offline.tone, "offline");
  assert.equal(offline.text, "Offline, 1 change waiting");
  assert.equal(offline.title, "The connection to the server was lost. Trying again in 5 s. Your changes are kept and sent when the connection is back.");
  assert.equal(offline.retry, true);
  const trying = describeStatus(state(link("connecting")), t, 0);
  assert.equal(trying.text, "Offline");
  assert.equal(trying.title, "The connection to the server was lost. Trying to reconnect…");
  assert.equal(trying.retry, false);
});

test("the first connect, a server out of reach, a refusal, a closed link", () => {
  assert.equal(describeStatus(state(link("connecting", { wasOpen: false }), { joined: false }), t, 0).text, "Connecting…");
  const unreachable = describeStatus(state(link("waiting", { wasOpen: false, retryAt: 900 }), { joined: false }), t, 0);
  assert.equal(unreachable.text, "Offline");
  assert.equal(unreachable.title, "The server cannot be reached. Trying again in 1 s.");
  const refused = describeStatus(state(link("refused", { reason: "no-access" })), t, 0);
  assert.deepEqual([refused.tone, refused.text, refused.title], ["error", "Not connected", "You have no access to this model. Its owner can give you a role."]);
  assert.equal(describeStatus(state(link("closed")), t, 0).text, "Disconnected");
});

test("the window title names the model and the connection state", () => {
  assert.equal(sharedTitle("Shop", describeStatus(state(link("open")), t, 0)), "Shop (Synced) — Beam EA");
});

test("notices name the change, the object and who got in the way", () => {
  const explain = (e) => `explained ${e.error}`;
  const move = { action: actionPhrase("Move", "Move", true), name: "Order", error: { error: "not-found", id: "x" }, by: "Anna" };
  assert.equal(discardedNotice(move, t, explain), "Your move of 'Order' was discarded: deleted by Anna");
  assert.equal(discardedNotice({ ...move, name: null, by: null }, t, explain), "Your move was discarded: it was deleted meanwhile");
  assert.equal(
    rejectedNotice({ ...move, error: { error: "changed", id: "x" }, by: "Bob" }, t, explain),
    "Your move of 'Order' was not accepted: changed meanwhile by Bob",
  );
  assert.equal(
    rejectedNotice({ ...move, error: { error: "not-allowed", violation: { reason: "not-allowed" } } }, t, explain),
    "Your move of 'Order' was not accepted: explained not-allowed",
  );
  assert.equal(undoSkippedNotice({ ...move, by: "Bob" }, false, t, explain), "Can't undo move of 'Order': deleted by Bob");
  assert.equal(undoSkippedNotice({ ...move, name: null }, true, t, explain), "Can't redo move: deleted by Anna");
  // German keeps the label as translated; English lower-cases the first letter in a sentence.
  assert.equal(actionPhrase("Move", "Verschieben", false), "Verschieben");
  assert.equal(actionPhrase("New Business Actor", "New Business Actor", true), "new Business Actor");
});
