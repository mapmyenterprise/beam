// Routes and the REST client of shared models (backlog 19.3) without a browser or server: a fake
// fetch answers as the Beam server would.
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { routeOf, appRoot, sharedUrl, socketUrl, apiUrl, servedByBeam, inviteToken } from "../src/collab/route.ts";
import { ServerApi, ApiError, dispositionName } from "../src/collab/api.ts";

test("a /m/<id> address is a shared model; the app's root is the folder above it", () => {
  const shared = new URL("https://beam.example/m/id-42");
  assert.deepEqual(routeOf(shared), { kind: "shared", model: "id-42" });
  assert.equal(appRoot(shared).href, "https://beam.example/");
  assert.deepEqual(routeOf(new URL("https://beam.example/m/id-42/")), { kind: "shared", model: "id-42" });
  // The app in a folder of the web server.
  const sub = new URL("https://example.org/tools/beam/m/a%20b?x=1");
  assert.deepEqual(routeOf(sub), { kind: "shared", model: "a b" });
  assert.equal(appRoot(sub).href, "https://example.org/tools/beam/");
  // Everything else is the local editor.
  assert.deepEqual(routeOf(new URL("https://beam.example/")), { kind: "local" });
  assert.deepEqual(routeOf(new URL("http://localhost:4173/index.html")), { kind: "local" });
  assert.deepEqual(routeOf(new URL("http://localhost:4173/m/")), { kind: "local" });
  assert.equal(appRoot(new URL("http://localhost:4173/index.html")).href, "http://localhost:4173/");
});

test("only a page beam-server marked asks the server anything (bug 140)", () => {
  const page = (marked) => ({ querySelector: (s) => (marked && s === 'meta[name="beam-server"]' ? {} : null) });
  assert.equal(servedByBeam(page(true)), true);
  assert.equal(servedByBeam(page(false)), false);
});

test("model, API and WebSocket addresses below the root", () => {
  const root = new URL("https://example.org/beam/");
  assert.equal(sharedUrl(root, "id-1").href, "https://example.org/beam/m/id-1");
  assert.equal(apiUrl(root, "models").href, "https://example.org/beam/api/models");
  assert.equal(socketUrl(root, "id-1"), "wss://example.org/beam/api/models/id-1/ws");
  assert.equal(socketUrl(new URL("http://localhost:8179/"), "m 2"), "ws://localhost:8179/api/models/m%202/ws");
});

/** A fetch that answers from a table of `METHOD path` → response, and records the calls. */
function fakeFetch(routes) {
  const calls = [];
  const f = async (url, init = {}) => {
    const u = new URL(url);
    const key = `${init.method ?? "GET"} ${u.pathname}${u.search}`;
    calls.push({ key, init });
    const answer = routes[key];
    if (answer instanceof Error) throw answer;
    if (!answer) return new Response("Not Found", { status: 404, statusText: "Not Found" });
    const { status = 200, json, body, headers = {} } = answer;
    if (json !== undefined) return new Response(JSON.stringify(json), { status, headers: { "content-type": "application/json", ...headers } });
    return new Response(body ?? null, { status, headers });
  };
  return { f, calls };
}

const ROOT = new URL("http://localhost:8179/");

test("probe: signed in, signed out, or no server at all", async () => {
  // As beam-server answers: the user with id, user name, name and admin flag.
  const signedIn = new ServerApi(ROOT, fakeFetch({ "GET /api/me": { json: { id: "u-1", username: "anna", name: "Anna Berg", admin: false } } }).f);
  assert.deepEqual(await signedIn.probe(), { server: true, account: { id: "u-1", name: "Anna Berg", admin: false } });
  const signedOut = new ServerApi(ROOT, fakeFetch({ "GET /api/me": { status: 401, json: { error: "unauthenticated", message: "Sign in first" } } }).f);
  assert.deepEqual(await signedOut.probe(), { server: true, account: null });
  // A plain web server: 404, or index.html for every path (a single-page fallback).
  assert.deepEqual(await new ServerApi(ROOT, fakeFetch({}).f).probe(), { server: false });
  const html = fakeFetch({ "GET /api/me": { body: "<!doctype html>", headers: { "content-type": "text/html" } } });
  assert.deepEqual(await new ServerApi(ROOT, html.f).probe(), { server: false });
  assert.deepEqual(await new ServerApi(ROOT, fakeFetch({ "GET /api/me": new TypeError("offline") }).f).probe(), { server: false });
  // A user without a display name shows the user name.
  const plain = new ServerApi(ROOT, fakeFetch({ "GET /api/me": { json: { id: "u-2", username: "bob", name: "" } } }).f);
  assert.deepEqual(await plain.probe(), { server: true, account: { id: "u-2", name: "bob", admin: false } });
});

test("login sends the name and password as JSON; a refusal is a typed error with the server's message", async () => {
  const ok = fakeFetch({ "POST /api/login": { json: { id: "u1", name: "Anna" } } });
  const api = new ServerApi(ROOT, ok.f);
  assert.deepEqual(await api.login("anna", "secret"), { id: "u1", name: "Anna", admin: false });
  assert.deepEqual(JSON.parse(ok.calls[0].init.body), { username: "anna", password: "secret" });
  assert.equal(ok.calls[0].init.credentials, "same-origin");

  const wrong = new ServerApi(
    ROOT,
    fakeFetch({ "POST /api/login": { status: 401, json: { error: "invalid-credentials", message: "Wrong user name or password" } } }).f,
  );
  await assert.rejects(wrong.login("anna", "nope"), (e) => e instanceof ApiError && e.kind === "unauthorized" && e.message === "Wrong user name or password");
  const busy = new ServerApi(
    ROOT,
    fakeFetch({ "POST /api/login": { status: 429, json: { error: "too-many-attempts", message: "Too many failed sign-ins" } } }).f,
  );
  await assert.rejects(busy.login("anna", "x"), (e) => e.kind === "rate-limited" && e.message === "Too many failed sign-ins");
  const plainText = new ServerApi(ROOT, fakeFetch({ "POST /api/login": { status: 502, body: "Bad Gateway" } }).f);
  await assert.rejects(plainText.login("anna", "x"), (e) => e.kind === "server" && e.message === "Bad Gateway");
  const down = new ServerApi(ROOT, fakeFetch({ "POST /api/login": new TypeError("Failed to fetch") }).f);
  await assert.rejects(down.login("anna", "x"), (e) => e.kind === "network");
});

test("the list of shared models, an upload and a download", async () => {
  const { f, calls } = fakeFetch({
    "GET /api/models": {
      json: [
        { id: "m-1", name: "Shop", created: 1766397600000, role: "owner" },
        { id: "m-2", name: "HR", created: 1766397700000, role: "viewer" },
      ],
    },
    "POST /api/models?name=My%20Model": { status: 201, json: { id: "m-3", name: "My Model", created: 1766397800000, role: "owner" } },
    "POST /api/models": { status: 201, json: { id: "m-4", name: "From the file", created: 1766397900000, role: "owner" } },
    "GET /api/models/m-1/file": { body: "<xml/>", headers: { "content-disposition": 'attachment; filename="Shop.archimate"', "x-beam-version": "42" } },
  });
  const api = new ServerApi(ROOT, f);
  assert.deepEqual(await api.models(), [
    { id: "m-1", name: "Shop", role: "owner", created: 1766397600000 },
    { id: "m-2", name: "HR", role: "viewer", created: 1766397700000 },
  ]);
  const shared = await api.upload(new TextEncoder().encode("<xml/>"), " My Model ");
  assert.equal(shared.id, "m-3");
  assert.equal(calls[1].init.headers["Content-Type"], "application/octet-stream");
  // Without a name the server takes the model's own.
  assert.equal((await api.upload(new TextEncoder().encode("<xml/>"))).name, "From the file");
  const file = await api.download("m-1");
  assert.equal(file.name, "Shop.archimate");
  assert.equal(file.version, 42);
  assert.equal(new TextDecoder().decode(file.bytes), "<xml/>");
});

test("file names from Content-Disposition", () => {
  assert.equal(dispositionName('attachment; filename="a b.archimate"'), "a b.archimate");
  assert.equal(dispositionName("attachment; filename*=UTF-8''M%C3%BCnchen.archimate"), "München.archimate");
  assert.equal(dispositionName("attachment"), null);
  assert.equal(dispositionName(null), null);
});

test("the signed-in user says whether they are an administrator", async () => {
  const api = new ServerApi(ROOT, fakeFetch({ "GET /api/me": { json: { id: "u-0", username: "admin", name: "Admin", admin: true } } }).f);
  assert.deepEqual(await api.probe(), { server: true, account: { id: "u-0", name: "Admin", admin: true } });
});

test("errors carry the server's code (story 138: wrong-password, rules, too-many-attempts)", async () => {
  const { f, calls } = fakeFetch({
    "POST /api/me/password": { status: 403, json: { error: "wrong-password", message: "The current password is wrong" } },
  });
  const api = new ServerApi(ROOT, f);
  await assert.rejects(api.changePassword("old", "new-password-1"), (e) => e instanceof ApiError && e.kind === "forbidden" && e.code === "wrong-password");
  assert.deepEqual(JSON.parse(calls[0].init.body), { current: "old", new: "new-password-1" });
  const rules = new ServerApi(
    ROOT,
    fakeFetch({ "POST /api/me/password": { status: 400, json: { error: "bad-request", message: "the password needs at least 8 characters" } } }).f,
  );
  await assert.rejects(rules.changePassword("a", "b"), (e) => e.kind === "invalid" && e.code === "bad-request" && /at least 8/.test(e.message));
  const busy = new ServerApi(
    ROOT,
    fakeFetch({ "POST /api/me/password": { status: 429, json: { error: "too-many-attempts", message: "Too many wrong passwords" } } }).f,
  );
  await assert.rejects(busy.changePassword("a", "b"), (e) => e.kind === "rate-limited" && e.code === "too-many-attempts");
  const ok = new ServerApi(ROOT, fakeFetch({ "POST /api/me/password": { status: 204 } }).f);
  await ok.changePassword("old", "new-password-1");
  const plain = new ServerApi(ROOT, fakeFetch({ "POST /api/me/password": { status: 502, body: "Bad Gateway" } }).f);
  await assert.rejects(plain.changePassword("a", "b"), (e) => e.code === null);
});

test("users: list, create, change, reset a password, delete (story 137)", async () => {
  const anna = { id: "u-1", username: "anna", name: "Anna Berg", admin: false, disabled: false, created: 1766397600000, lastSignIn: 1766397700000 };
  const { f, calls } = fakeFetch({
    "GET /api/users": { json: [anna, { ...anna, id: "u-2", username: "bob", lastSignIn: null, disabled: true }] },
    "POST /api/users": { status: 201, json: { ...anna, id: "u-3", username: "carl", name: "carl" } },
    "PATCH /api/users/u-1": { json: { ...anna, admin: true } },
    "POST /api/users/u-1/password": { status: 204 },
    "DELETE /api/users/u-2": { status: 204 },
  });
  const api = new ServerApi(ROOT, f);
  const users = await api.users();
  assert.deepEqual(users[0], anna);
  assert.equal(users[1].lastSignIn, null);
  assert.equal(users[1].disabled, true);
  const made = await api.createUser({ username: "carl", password: "initial-pass-1", name: "", admin: false });
  assert.equal(made.username, "carl");
  assert.deepEqual(JSON.parse(calls[1].init.body), { username: "carl", password: "initial-pass-1", name: "", admin: false });
  assert.equal((await api.updateUser("u-1", { admin: true })).admin, true);
  assert.equal(calls[2].init.method, "PATCH");
  assert.deepEqual(JSON.parse(calls[2].init.body), { admin: true });
  await api.resetPassword("u-1", "another-pass-1");
  assert.deepEqual(JSON.parse(calls[3].init.body), { password: "another-pass-1" });
  await api.deleteUser("u-2");
  assert.equal(calls[4].key, "DELETE /api/users/u-2");
  const last = new ServerApi(
    ROOT,
    fakeFetch({ "PATCH /api/users/u-0": { status: 409, json: { error: "last-admin", message: "The server keeps at least one administrator" } } }).f,
  );
  await assert.rejects(last.updateUser("u-0", { admin: false }), (e) => e.status === 409 && e.code === "last-admin");
});

test("grants and invite links (story 139)", async () => {
  const { f, calls } = fakeFetch({
    "GET /api/models/m-1/grants": { json: [{ user: { id: "u-1", username: "anna", name: "Anna Berg", admin: false }, role: "owner" }] },
    "PUT /api/models/m-1/grants/bob": { status: 204 },
    "DELETE /api/models/m-1/grants/bob": { status: 204 },
    "GET /api/models/m-1/invites": {
      json: [{ id: "i-1", role: "viewer", created: 1, createdBy: "Anna Berg", expires: 2, once: true, uses: 0 }],
    },
    "POST /api/models/m-1/invites": {
      status: 201,
      json: { id: "i-2", role: "editor", created: 1, createdBy: "Anna Berg", expires: 2, once: false, uses: 0, token: "abc123", path: "m/m-1#invite=abc123" },
    },
    "DELETE /api/models/m-1/invites/i-1": { status: 204 },
    "POST /api/models/m-1/invites/accept": { json: { id: "m-1", name: "Shop", created: 5, role: "editor" } },
  });
  const api = new ServerApi(ROOT, f);
  assert.deepEqual(await api.grants("m-1"), [{ id: "u-1", username: "anna", name: "Anna Berg", role: "owner" }]);
  await api.setGrant("m-1", "bob", "viewer");
  assert.deepEqual(JSON.parse(calls[1].init.body), { role: "viewer" });
  await api.removeGrant("m-1", "bob");
  const open = await api.invites("m-1");
  assert.equal(open[0].once, true);
  assert.equal("token" in open[0], false);
  const made = await api.createInvite("m-1", { role: "editor", days: 7, once: false });
  assert.equal(made.token, "abc123");
  assert.equal(new URL(made.path, ROOT).href, "http://localhost:8179/m/m-1#invite=abc123");
  assert.deepEqual(JSON.parse(calls[4].init.body), { role: "editor", days: 7, once: false });
  await api.revokeInvite("m-1", "i-1");
  const model = await api.acceptInvite("m-1", "abc123");
  assert.deepEqual(model, { id: "m-1", name: "Shop", role: "editor", created: 5 });
  // The token is in the body of that one request, never in an address.
  assert.deepEqual(JSON.parse(calls[6].init.body), { token: "abc123" });
  assert.ok(calls.every((c) => !c.key.includes("abc123")));
  for (const [status, error] of [
    [404, "invalid-invite"],
    [410, "invite-expired"],
    [410, "invite-used"],
  ]) {
    const bad = new ServerApi(ROOT, fakeFetch({ "POST /api/models/m-1/invites/accept": { status, json: { error, message: "x" } } }).f);
    await assert.rejects(bad.acceptInvite("m-1", "t"), (e) => e.status === status && e.code === error);
  }
});

test("the token of an invite link is read from the fragment", () => {
  assert.equal(inviteToken("#invite=0123abcd"), "0123abcd");
  assert.equal(inviteToken("#x=1&invite=tok"), "tok");
  assert.equal(inviteToken(""), null);
  assert.equal(inviteToken("#invite="), null);
  assert.equal(inviteToken("#other=1"), null);
  assert.equal(inviteToken(`#invite=${"a".repeat(300)}`), null);
});

test("access tokens: listed without the token, made to read, revoked by their id", async () => {
  const info = { id: "t-1", name: "CI", scopes: ["model:read"], created: 1, expires: 2, lastUsed: null };
  const { f, calls } = fakeFetch({
    "GET /api/me/tokens": { json: [info] },
    "POST /api/me/tokens": { status: 201, json: { ...info, token: "beam_pat_x" } },
    "DELETE /api/me/tokens/t-1": { status: 204, body: null },
  });
  const api = new ServerApi(ROOT, f);
  const listed = { id: "t-1", name: "CI", created: 1, expires: 2, lastUsed: null, writes: false };
  assert.deepEqual(await api.tokens(), [listed]);
  assert.deepEqual(await api.createToken({ name: "CI", days: 30, writes: false }), { ...listed, token: "beam_pat_x" });
  assert.deepEqual(JSON.parse(calls[1].init.body), { name: "CI", days: 30, scopes: ["model:read"] });
  await api.createToken({ name: "CI", days: 30, writes: true });
  assert.deepEqual(JSON.parse(calls[2].init.body).scopes, ["model:read", "model:write"]);
  await api.revokeToken("t-1");
  assert.equal(calls.length, 4);
});

test("the audit log is asked with the filters that are set, and exported as bytes (74)", async () => {
  const page = { entries: [], next: 7, keepDays: 365 };
  const { f } = fakeFetch({
    "GET /api/audit": { json: page },
    "GET /api/audit?event=signIn%2CsignOut&user=u-1&from=0&before=7": { json: { ...page, next: null } },
    "GET /api/audit/export?model=m-1": { body: "seq", headers: { "x-beam-more": "true" } },
  });
  const api = new ServerApi(ROOT, f);
  assert.equal((await api.audit({ event: undefined }, null)).next, 7);
  assert.equal((await api.audit({ event: "signIn,signOut", user: "u-1", from: 0 }, 7)).next, null);
  const file = await api.exportAudit({ model: "m-1" });
  assert.deepEqual([new TextDecoder().decode(file.bytes), file.more], ["seq", true]);
});
