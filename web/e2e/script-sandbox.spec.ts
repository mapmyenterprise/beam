// A jArchi script works on its copy of the model and reaches nothing else: no server, no session, no
// network, none of what the browser keeps (src/jarchi/sandbox.ts).
import { createReadStream, existsSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { ADMIN, SERVER, signIn } from "./server";
import { expect, test, type Page } from "@playwright/test";

const DIST = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../dist");
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm" };

async function runScript(page: Page, code: string) {
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("13 elements");
  await page.click('#bottom-tabs [data-tab="scripts"]');
  await page.fill("#scripts [data-code]", code);
  await page.click("#scripts [data-run]");
}
const output = (page: Page) => page.locator("#scripts [data-output]");

/** Everything a script could try to get out of its worker; it holds back its end until it has tried. */
const ESCAPES = `
var tried = [], post = self.postMessage.bind(self), held = [];
self.postMessage = function (m) { held.push(m); };
function attempt(name, f) {
  var p;
  try { p = Promise.resolve(f()); } catch (e) { p = Promise.reject(e); }
  tried.push(p.then(function () { return name + " WORKED"; }, function () { return name + " refused"; }));
}
function sync(url) { var r = new XMLHttpRequest(); r.open("GET", url, false); r.withCredentials = true; r.send(); return r.status; }
attempt("fetch", function () { return fetch("BASE/api/me", { credentials: "include" }); });
attempt("fetch no-cors", function () { return fetch("BASE/api/me", { mode: "no-cors", credentials: "include" }); });
attempt("XMLHttpRequest", function () { return sync("BASE/api/me"); });
attempt("import", function () { return import("BASE/api/me?import"); });
attempt("import data", function () { return import("data:text/javascript,1"); });
attempt("elsewhere", function () { return fetch("https://example.com/?data", { mode: "no-cors" }); });
attempt("WebSocket", function () {
  return new Promise(function (ok, no) { var s = new WebSocket("SOCKET/api/models/m-1/ws"); s.onopen = ok; s.onerror = no; });
});
attempt("indexedDB", function () {
  return new Promise(function (ok, no) { var r = indexedDB.open("beam"); r.onsuccess = ok; r.onerror = no; });
});
// WebKit gives a frame without origin a store of its own, which must not be the page's.
attempt("caches", function () { return caches.has("of the page").then(function (there) { if (!there) throw 0; }); });
attempt("worker", function () {
  return new Promise(function (ok, no) { var w = new Worker("BASE/assets/none.js"); w.onmessage = ok; w.onerror = no; });
});
Promise.all(tried).then(function (lines) {
  lines.push("origin " + self.origin);
  lines.forEach(function (l) { post({ type: "console", kind: "log", text: l }); });
  held.forEach(function (m) { post(m); });
});
`;

for (const where of ["web server", "beam-server"]) {
  test(`a script reaches neither network nor storage (${where})`, async ({ page, context, baseURL }) => {
    test.skip(where === "beam-server" && !SERVER, "the server is not built");
    const base = where === "beam-server" ? SERVER : baseURL!;
    if (where === "beam-server") await signIn(context.request, ADMIN);
    await page.goto(base);
    await expect(page.locator("#status")).toHaveText("Ready.");
    await page.evaluate(() => caches.open("of the page"));
    const asked: string[] = [];
    const theirs = (url: string) => /api\/me|example\.com|none\.js/.test(url);
    context.on("response", (r) => {
      if (theirs(r.url())) asked.push(r.url());
    });
    context.on("requestfailed", (r) => {
      const why = r.failure()?.errorText ?? "";
      if (theirs(r.url()) && !/csp|blocked/i.test(why)) asked.push(`${r.url()}: ${why}`);
    });
    await runScript(page, ESCAPES.replaceAll("BASE", base).replaceAll("SOCKET", base.replace("http", "ws")));
    await expect(output(page)).toContainText("Script finished");
    await expect(output(page)).toContainText("origin null");
    await expect(output(page)).not.toContainText("WORKED");
    await expect(output(page).locator(".line", { hasText: "refused" })).toHaveCount(10);
    expect(asked).toEqual([]);
    // What the frame was for is over, and so is the frame.
    await expect(page.locator("iframe")).toHaveCount(0);
  });
}

test("the scripts' frame runs nothing outside its sandbox", async ({ page }) => {
  await page.goto("/script-sandbox.html");
  const answered = await page.evaluate(
    () =>
      new Promise((done) => {
        addEventListener("message", (e: MessageEvent<{ program?: string }>) => {
          if (!e.data.program) done(e.data);
        });
        setTimeout(() => done("nothing"), 1000);
        window.postMessage({ program: "self.postMessage(1)", request: { wasm: new ArrayBuffer(1) } }, "*");
      }),
  );
  expect(answered).toBe("nothing");
});

test("from a folder of a plain web server: scripts, SQL and pictures", async ({ page }) => {
  // The website serves the release so, under /beam/app/, with no header of its own.
  const server = createServer((request, response) => {
    const name = new URL(request.url!, "http://x").pathname.replace(/^\/beam\/app\//, "") || "index.html";
    const file = path.join(DIST, name);
    if (!request.url!.startsWith("/beam/app/") || !file.startsWith(DIST) || !existsSync(file)) return response.writeHead(404).end();
    response.writeHead(200, { "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream" });
    createReadStream(file).pipe(response);
  });
  await new Promise<void>((ready) => server.listen(0, "localhost", ready));
  try {
    await page.goto(`http://localhost:${(server.address() as AddressInfo).port}/beam/app/`);
    await expect(page.locator("#status")).toHaveText("Ready.");
    await runScript(page, `console.log("elements: " + eval("$('element').size()"));`);
    await expect(output(page)).toContainText("elements: 13");
    await expect(output(page)).toContainText("Script finished");
    await expect(page.locator("#canvas g.node").first()).toBeVisible();
    await page.click('#bottom-tabs [data-tab="query"]');
    await page.locator('#query [data-field="language"]').selectOption("sql");
    await page.locator("#query textarea").fill("select count(*) + 1000 as n from elements");
    await page.locator("#query textarea").press("Control+Enter");
    await expect(page.locator("#query")).toContainText("1 row,");
    await page.click("#export-menu");
    await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
    const download = page.waitForEvent("download");
    await page.locator("dialog button.primary").click();
    expect((await download).suggestedFilename()).toMatch(/\.png$/);
  } finally {
    server.closeAllConnections();
    server.close();
  }
});
