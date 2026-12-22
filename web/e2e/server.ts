// The real Beam server for the two-browser tests (backlog 19.3, 19.5, 19.6): playwright.config.ts
// starts `beam-server` (memory store, the built web app, port BEAM_SERVER_PORT = 8179) when the
// binary is built (`cargo build -p beam-server`) and sets BEAM_SERVER_URL; without it these tests
// are skipped. The admin made at the start creates the users and the shared models over the REST API.
import { readFileSync } from "node:fs";
import type { APIRequestContext, Browser, BrowserContext, Page } from "@playwright/test";
import { expect } from "@playwright/test";

export const SERVER = process.env.BEAM_SERVER_URL ?? "";
export const ADMIN = { username: "admin", password: "admin-password-for-ui-tests" };
export const ANNA = { username: "anna", password: "anna-password-1", name: "Anna Berg" };
export const BOB = { username: "bob", password: "bob-password-1", name: "Bob Stone" };

const BASIC = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url));

async function ok(response: Awaited<ReturnType<APIRequestContext["post"]>>, what: string) {
  if (!response.ok()) throw new Error(`${what}: ${response.status()} ${await response.text()}`);
  return response;
}

/** Sign `request` in (its cookies are the browser context's when it is `context.request`). */
export async function signIn(request: APIRequestContext, user: { username: string; password: string }) {
  await ok(await request.post(`${SERVER}/api/login`, { data: { username: user.username, password: user.password } }), `sign in ${user.username}`);
}

/** The users exist (a second run against a server that is still up finds them). */
export async function ensureUsers(admin: APIRequestContext) {
  for (const u of [ANNA, BOB]) {
    const r = await admin.post(`${SERVER}/api/users`, { data: { username: u.username, password: u.password, name: u.name } });
    if (!r.ok() && r.status() !== 409) throw new Error(`create ${u.username}: ${r.status()} ${await r.text()}`);
  }
}

/** A new shared model from the sample, Anna and Bob its editors; its id. */
export async function newSharedModel(admin: APIRequestContext, name: string): Promise<string> {
  const r = await ok(
    await admin.post(`${SERVER}/api/models?name=${encodeURIComponent(name)}`, { data: BASIC, headers: { "Content-Type": "application/octet-stream" } }),
    "upload",
  );
  const { id } = (await r.json()) as { id: string };
  for (const u of [ANNA, BOB])
    await ok(await admin.put(`${SERVER}/api/models/${id}/grants/${u.username}`, { data: { role: "editor" } }), `grant ${u.username}`);
  return id;
}

/** A browser context signed in as `user`, on shared model `id`, with the model shown. */
export async function openAs(browser: Browser, user: { username: string; password: string }, id: string): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1400, height: 1100 } });
  // Exact positions are compared between the two windows: no snapping.
  await context.addInitScript(() => localStorage.setItem("beam.canvas", JSON.stringify({ snapToGrid: false, guides: false, spacing: false })));
  await signIn(context.request, user);
  const page = await context.newPage();
  // The server's <base> is there before the browser reads ahead: nothing is looked for below /m/.
  const misplaced: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("/m/assets/")) misplaced.push(r.url());
  });
  await page.goto(`${SERVER}/m/${id}`);
  await expect(page.locator("#sync-status")).toHaveText(/Synced/, { timeout: 15_000 });
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships, 2 views");
  expect(misplaced).toEqual([]);
  return { context, page };
}
