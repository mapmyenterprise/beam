// Live collaboration through the WASM API without a browser or a server (backlog 19.1, 19.6;
// docs/architecture/collaboration-client.md). The server here is a stand-in that commits every
// submit with the ops the client logged (the real one runs the command again with the same ids and
// gets the same ops; crates/archimate-core/tests/sync_*.rs test that side).
//   npm run wasm && npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync, ArchiModel } from "../src/pkg/archimate.js";

initSync({ module: readFileSync(new URL("../src/pkg/archimate_bg.wasm", import.meta.url)) });
const FILE = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url)).toString("base64");
const CUSTOMER = "id-50a15649314e4be7a303cc1c540020ab";
const ORDER = "id-b303bbbee93d49c5ba2003301b5d7325";

const text = (msg) => JSON.stringify(msg);
const nameOf = (model, id) => model.inspect(id).name;

/** A shared model for `user`, joined and filled with the fixture at `version`; the server takes messages up to `maxMessage`. */
function joined(user, seed, version = 0, maxMessage = undefined) {
  const model = ArchiModel.forCollaboration(seed);
  const join = JSON.parse(model.syncJoin("m1"));
  assert.deepEqual(join, { type: "join", model: "m1", protocol: 1, version: null }, "the first join asks for the whole model");
  model.syncReceive(text({ type: "joined", you: { session: `s-${user}`, user, name: user, color: "#e11d48", role: "editor" }, peers: [], maxMessage }));
  const report = model.syncReceive(text({ type: "snapshot", version, file: FILE }));
  assert.equal(report.reload, true);
  assert.deepEqual(report.status, { status: "synced", version, pending: 0 });
  return model;
}

/** What the server commits for the client's `submit` (or `undo`) `msg` as `version`. */
function committed(model, msg, version, author) {
  const logged = model
    .transactionsSince(0)
    .map((t) => JSON.parse(t))
    .find((t) => t.id === msg.tx);
  const applied = { version, tx: msg.tx, author, time: 1, label: logged.label, ops: logged.ops };
  if (logged.kind !== "do") Object.assign(applied, { kind: logged.kind, of: msg.of });
  if (logged.restores != null) applied.restores = logged.restores;
  return applied;
}

test("a shared model fills from the snapshot and its own edits are confirmed", () => {
  const anna = joined("anna", 1n, 5);
  assert.equal(anna.isShared(), true);
  assert.equal(anna.summary().elements > 10, true);
  anna.execute({ type: "rename", id: CUSTOMER, name: "Client" });
  const flushed = anna.syncFlush();
  assert.equal(flushed.send.length, 1);
  const submit = JSON.parse(flushed.send[0]);
  assert.equal(submit.type, "submit");
  assert.equal(submit.base, 5);
  assert.equal(typeof submit.ids, "number", "the id stream travels with the command");
  assert.deepEqual(flushed.status, { status: "syncing", version: 5, pending: 1 });
  const ack = anna.syncReceive(text({ type: "ack", applied: committed(anna, submit, 6, "anna") }));
  assert.deepEqual(ack.status, { status: "synced", version: 6, pending: 0 });
  assert.equal(ack.change, null, "confirmed as predicted: nothing to redraw");
  assert.equal(nameOf(anna, CUSTOMER), "Client");
});

test("someone else's change comes as one change event, and a pending edit stays on top", () => {
  const anna = joined("anna", 1n);
  const bob = joined("bob", 2n);
  bob.execute({ type: "rename", id: ORDER, name: "Purchase" });
  bob.syncFlush();
  anna.execute({ type: "rename", id: CUSTOMER, name: "Client" });
  const submit = JSON.parse(anna.syncFlush().send[0]);
  const report = bob.syncReceive(text({ type: "applied", applied: committed(anna, submit, 1, "anna") }));
  assert.equal(report.change.label, "Rename");
  assert.equal(report.change.seq, bob.version());
  assert.equal(report.change.touched.includes(CUSTOMER), true);
  assert.equal(nameOf(bob, CUSTOMER), "Client");
  assert.equal(nameOf(bob, ORDER), "Purchase", "Bob's own pending rename was run again on top");
  assert.deepEqual(report.status, { status: "syncing", version: 1, pending: 1 });
});

test("an edit of something deleted meanwhile is discarded with a notice", () => {
  const anna = joined("anna", 1n);
  const bob = joined("bob", 2n);
  bob.execute({ type: "rename", id: CUSTOMER, name: "Client" });
  bob.syncFlush();
  anna.execute({ type: "deleteFromModel", ids: [CUSTOMER] });
  const submit = JSON.parse(anna.syncFlush().send[0]);
  const report = bob.syncReceive(text({ type: "applied", applied: committed(anna, submit, 1, "anna") }));
  assert.equal(report.notices.length, 1);
  const n = report.notices[0];
  assert.deepEqual([n.kind, n.label, n.subject, n.by], ["discarded", "Rename", "Customer", "anna"]);
  assert.deepEqual(n.error, { error: "not-found", id: CUSTOMER });
  // The server refuses Bob's rename later; he has been told already.
  const reject = bob.syncReceive(text({ type: "reject", tx: n.tx, error: n.error }));
  assert.deepEqual([reject.notices.length, reject.status.status], [0, "synced"]);
});

test("undo in a shared model is per user and waits for the change it reverts", () => {
  const anna = joined("anna", 1n);
  anna.execute({ type: "rename", id: CUSTOMER, name: "Client" });
  const submit = JSON.parse(anna.syncFlush().send[0]);
  assert.equal(anna.undo(), "Rename");
  assert.equal(nameOf(anna, CUSTOMER), "Customer", "undone here at once");
  const history = anna.history();
  assert.deepEqual([history.undo, history.redo, history.dirty], [undefined, "Rename", false]);
  assert.equal(anna.syncFlush().send.length, 0, "the undo names the rename's version, which comes with the ack");
  const ack = anna.syncReceive(text({ type: "ack", applied: committed(anna, submit, 1, "anna") }));
  assert.equal(ack.send.length, 1);
  const undo = JSON.parse(ack.send[0]);
  assert.deepEqual([undo.type, undo.of, undo.base], ["undo", 1, 1]);
  const confirmed = anna.syncReceive(text({ type: "ack", applied: committed(anna, undo, 2, "anna") }));
  assert.deepEqual(confirmed.status, { status: "synced", version: 2, pending: 0 });
});

test("a restore from the history shows its mark to the others", () => {
  const anna = joined("anna", 1n);
  const bob = joined("bob", 2n);
  const commit = (model, user, version) => {
    const submit = JSON.parse(model.syncFlush().send[0]);
    const applied = committed(model, submit, version, user);
    model.syncReceive(text({ type: "ack", applied }));
    (model === anna ? bob : anna).syncReceive(text({ type: "applied", applied }));
    return submit;
  };
  anna.execute({ type: "rename", id: CUSTOMER, name: "Client" });
  commit(anna, "anna", 1);
  bob.execute(bob.objectHistory(CUSTOMER)[0].changes[0].restore);
  const submit = commit(bob, "bob", 2);
  assert.deepEqual([submit.command.type, submit.command.reverts], ["restore", 1]);
  const [restore, renamed] = anna.objectHistory(CUSTOMER);
  assert.deepEqual([restore.author, restore.label, restore.restores], ["bob", "Restore Name", 1]);
  assert.equal(renamed.changes[0].restoredIn, 2);
  assert.equal(nameOf(anna, CUSTOMER), "Customer");
});

test("a script run in a shared model is one change, made on the model as it is when it ends", () => {
  const anna = joined("anna", 1n);
  const bob = joined("bob", 2n);
  const copy = ArchiModel.fromXml(anna.toXml(), 5n);
  assert.equal(copy.changes(), undefined, "nothing yet");
  copy.rename(CUSTOMER, "Scripted");
  // While it runs: an own change and one of Bob's.
  anna.execute({ type: "rename", id: ORDER, name: "Purchase" });
  const first = JSON.parse(anna.syncFlush().send[0]);
  anna.syncReceive(text({ type: "ack", applied: committed(anna, first, 1, "anna") }));
  bob.syncReceive(text({ type: "applied", applied: committed(anna, first, 1, "anna") }));
  bob.execute({ type: "setDocumentation", id: CUSTOMER, text: "Bob's" });
  const second = JSON.parse(bob.syncFlush().send[0]);
  anna.syncReceive(text({ type: "applied", applied: committed(bob, second, 2, "bob") }));

  assert.equal(anna.applyChanges(copy.changes(), "Script", copy.summary().id), 0, "nothing left out");
  const { send } = anna.syncFlush();
  assert.equal(send.length, 1);
  const submit = JSON.parse(send[0]);
  assert.deepEqual([submit.command.type, submit.command.label], ["applyPatch", "Script"]);
  assert.deepEqual(submit.command.patch.ops, [{ op: "setName", id: CUSTOMER, name: "Scripted" }], "only what the script changed");
  assert.equal(nameOf(anna, CUSTOMER), "Scripted");
  assert.equal(nameOf(anna, ORDER), "Purchase");
  assert.equal(anna.inspect(CUSTOMER).documentation, "Bob's");
  const ack = anna.syncReceive(text({ type: "ack", applied: { ...committed(anna, submit, 3, "anna"), of: undefined } }));
  assert.deepEqual(ack.status, { status: "synced", version: 3, pending: 0 });
  assert.equal(anna.undo(), "Script");
  assert.equal(nameOf(anna, CUSTOMER), "Customer");
  assert.equal(nameOf(anna, ORDER), "Purchase");
  assert.equal(ArchiModel.newModel("local", 3n).isShared(), false);
});

test("an import larger than the server takes is refused and changes nothing", () => {
  const anna = joined("anna", 1n, 0, 2000);
  const csv = `"ID","Type","Name","Documentation","Specialization"\n"new-1","BusinessActor","Big","${"x".repeat(3000)}",""\n`;
  const before = anna.toXml();
  assert.throws(
    () => anna.importCsv(csv, undefined, undefined),
    (e) => {
      const error = JSON.parse(e.message);
      return error.error === "too-large" && error.limit === 2000 && error.size > 3000;
    },
  );
  assert.equal(anna.toXml(), before);
  assert.deepEqual([anna.syncFlush().send.length, anna.syncFlush().notices.length], [0, 0]);
  anna.importCsv(csv.replace(/x+/, "small"), undefined, undefined);
  assert.equal(anna.syncFlush().send.length, 1);
});

test("offline edits are kept and sent again after the next join", () => {
  const anna = joined("anna", 1n);
  anna.syncDisconnected();
  anna.execute({ type: "rename", id: CUSTOMER, name: "Client" });
  const offline = anna.syncFlush();
  assert.deepEqual([offline.send.length, offline.status.status, offline.status.pending], [0, "offline", 1]);
  const join = JSON.parse(anna.syncJoin("m1"));
  assert.equal(join.version, 0, "a rejoin asks for what was missed");
  const caught = anna.syncReceive(text({ type: "catchup", transactions: [] }));
  assert.equal(caught.send.length, 1);
  assert.equal(JSON.parse(caught.send[0]).type, "submit");
});
