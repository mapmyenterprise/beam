// Routes and the REST client of shared models (backlog 19.3) without a browser or server: a fake
// fetch answers as the Beam server would.
//   npm run test:unit
import { test } from "node:test";
import assert from "node:assert/strict";
import { routeOf, appRoot, sharedUrl, socketUrl, apiUrl, servedByBeam } from "../src/collab/route.ts";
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
  assert.deepEqual(await signedIn.probe(), { server: true, account: { id: "u-1", name: "Anna Berg" } });
  const signedOut = new ServerApi(ROOT, fakeFetch({ "GET /api/me": { status: 401, json: { error: "unauthenticated", message: "Sign in first" } } }).f);
  assert.deepEqual(await signedOut.probe(), { server: true, account: null });
  // A plain web server: 404, or index.html for every path (a single-page fallback).
  assert.deepEqual(await new ServerApi(ROOT, fakeFetch({}).f).probe(), { server: false });
  const html = fakeFetch({ "GET /api/me": { body: "<!doctype html>", headers: { "content-type": "text/html" } } });
  assert.deepEqual(await new ServerApi(ROOT, html.f).probe(), { server: false });
  assert.deepEqual(await new ServerApi(ROOT, fakeFetch({ "GET /api/me": new TypeError("offline") }).f).probe(), { server: false });
  // A user without a display name shows the user name.
  const plain = new ServerApi(ROOT, fakeFetch({ "GET /api/me": { json: { id: "u-2", username: "bob", name: "" } } }).f);
  assert.deepEqual(await plain.probe(), { server: true, account: { id: "u-2", name: "bob" } });
});

test("login sends the name and password as JSON; a refusal is a typed error with the server's message", async () => {
  const ok = fakeFetch({ "POST /api/login": { json: { id: "u1", name: "Anna" } } });
  const api = new ServerApi(ROOT, ok.f);
  assert.deepEqual(await api.login("anna", "secret"), { id: "u1", name: "Anna" });
  assert.deepEqual(JSON.parse(ok.calls[0].init.body), { username: "anna", password: "secret" });
  assert.equal(ok.calls[0].init.credentials, "same-origin");

  const wrong = new ServerApi(ROOT, fakeFetch({ "POST /api/login": { status: 401, json: { error: "invalid-credentials", message: "Wrong user name or password" } } }).f);
  await assert.rejects(wrong.login("anna", "nope"), (e) => e instanceof ApiError && e.kind === "unauthorized" && e.message === "Wrong user name or password");
  const busy = new ServerApi(ROOT, fakeFetch({ "POST /api/login": { status: 429, json: { error: "too-many-attempts", message: "Too many failed sign-ins" } } }).f);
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
