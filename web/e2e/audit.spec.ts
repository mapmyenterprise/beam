// The audit log and the server's status in the browser (stories 74, 170), against the real `beam-server`:
// an administrator reads, filters and exports the log, in English and German and in a narrow window; a
// backup that fell behind is a notice with what to do. What the server writes is tested in Rust
// (crates/beam-server/tests/audit.rs); the server of these tests makes no backups, so its status is played.
import { readFileSync } from "node:fs";
import { expect, test, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { ADMIN, ANNA, SERVER, ensureUsers, newSharedModel, signIn } from "./server";

const SCREENS = "test-results/screens";
const RUN = Date.now().toString(36);

test.skip(!SERVER, "beam-server is not built (cargo build -p beam-server)");

let admin: APIRequestContext;

test.beforeAll(async ({ playwright }) => {
  admin = await playwright.request.newContext();
  await signIn(admin, ADMIN);
  await ensureUsers(admin);
});

test.afterAll(async () => {
  await admin?.dispose();
});

async function windowFor(browser: Browser, user: { username: string; password: string }, options: { lang?: string; width?: number; status?: object } = {}) {
  const context = await browser.newContext({ viewport: { width: options.width ?? 1400, height: 900 }, acceptDownloads: true });
  await context.addInitScript((lang) => localStorage.setItem("beam.lang", lang), options.lang ?? "en");
  await signIn(context.request, user);
  const page = await context.newPage();
  const asked: string[] = [];
  await page.route("**/api/status", async (route) => {
    asked.push(route.request().url());
    await (options.status ? route.fulfill({ json: options.status }) : route.continue());
  });
  await page.goto(`${SERVER}/`);
  await expect(page.locator("#account-menu")).toBeVisible();
  return { context, page, asked };
}

async function accountMenu(page: Page, label: string) {
  await page.click("#account-menu");
  await page.locator('.menu [role="menuitem"]', { hasText: label }).click();
}

/** No part of the dialog is outside the window, and it does not scroll sideways. */
async function fits(page: Page, dialog: string) {
  const over = await page.locator(dialog).evaluate((d) => ({
    left: d.getBoundingClientRect().left,
    right: window.innerWidth - d.getBoundingClientRect().right,
    inside: d.scrollWidth - d.clientWidth,
  }));
  expect(over.left).toBeGreaterThanOrEqual(0);
  expect(over.right).toBeGreaterThanOrEqual(0);
  expect(over.inside).toBeLessThanOrEqual(0);
}

test("an administrator reads, filters and exports the audit log (74)", async ({ browser }) => {
  const name = `Audited <b>${RUN}</b>`;
  const id = await newSharedModel(admin, name);
  expect((await admin.get(`${SERVER}/api/models/${id}/file`)).ok()).toBe(true);
  expect((await admin.post(`${SERVER}/api/models/${id}/invites`, { data: { role: "viewer", days: 3 } })).ok()).toBe(true);

  const a = await windowFor(browser, ADMIN);
  await accountMenu(a.page, "Audit Log…");
  const dlg = a.page.locator("dialog.audit");
  await expect(dlg.locator("tbody tr").first()).toBeVisible();
  // Everything on one model: the newest first, names as text and never as markup.
  await dlg.getByRole("combobox", { name: "Model", exact: true }).selectOption({ label: name });
  await expect(dlg.locator("tbody tr")).toHaveCount(5);
  await expect(dlg.locator("tbody td.what")).toHaveText([
    `Made an invite link to “${name}”: Viewer, valid for 3 days`,
    `Downloaded “${name}” (version 0)`,
    `Bob Stone in “${name}”: Editor (before: no role)`,
    `Anna Berg in “${name}”: Editor (before: no role)`,
    `Put the model “${name}” on the server`,
  ]);
  await expect(dlg.locator("tbody td.who").first()).toHaveText("admin");
  await expect(dlg.getByRole("status")).toHaveText("5 entries. Entries are kept for 365 days.");
  await a.page.screenshot({ path: `${SCREENS}/74-audit-log.png` });
  await dlg.getByRole("combobox", { name: "User", exact: true }).selectOption({ label: ANNA.name });
  await expect(dlg.locator("tbody tr")).toHaveCount(1);
  await dlg.getByRole("combobox", { name: "User", exact: true }).selectOption({ label: "Everyone" });
  await dlg.getByRole("combobox", { name: "What", exact: true }).selectOption({ label: "Models and downloads" });
  await expect(dlg.locator("tbody tr")).toHaveCount(2);
  // A day before today has nothing about it, today has.
  await dlg.getByLabel("Until").fill("2020-01-01");
  await expect(dlg.getByRole("status")).toHaveText("There is nothing in the log for this choice.");
  const today = await a.page.evaluate(() => {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  });
  await dlg.getByLabel("Until").fill(today);
  await dlg.getByLabel("From").fill(today);
  await expect(dlg.locator("tbody tr")).toHaveCount(2);

  const [file] = await Promise.all([a.page.waitForEvent("download"), dlg.getByRole("button", { name: "Export as CSV" }).click()]);
  expect(file.suggestedFilename()).toMatch(/^beam-audit-log-\d{4}-\d\d-\d\d\.csv$/);
  const csv = readFileSync(await file.path(), "utf8");
  expect(csv.trim().split("\r\n")).toHaveLength(3);
  expect(csv).toContain("modelDownloaded");
  await expect(dlg.getByRole("status")).toHaveText("Exported.");
  await dlg.getByRole("button", { name: "Close" }).click();
  await expect(dlg).toHaveCount(0);
  await a.context.close();
});

test("older entries come page by page; German, in a narrow window (74)", async ({ browser }) => {
  // More than one page of this model.
  const id = await newSharedModel(admin, `Seiten ${RUN}`);
  for (let i = 0; i < 110; i++) await admin.get(`${SERVER}/api/models/${id}/file`);
  const a = await windowFor(browser, ADMIN, { lang: "de", width: 420 });
  await accountMenu(a.page, "Audit-Protokoll…");
  const dlg = a.page.locator("dialog.audit");
  await dlg.getByRole("combobox", { name: "Modell", exact: true }).selectOption(id);
  await expect(dlg.getByRole("status")).toHaveText("Die neuesten 100 Einträge.");
  await expect(dlg.locator("tbody tr")).toHaveCount(100);
  await dlg.getByRole("button", { name: "Ältere Einträge zeigen" }).click();
  await expect(dlg.locator("tbody tr")).toHaveCount(113);
  await expect(dlg.locator("tbody td.what").last()).toHaveText(`Hat das Modell „Seiten ${RUN}“ auf den Server gestellt`);
  await expect(dlg.getByRole("button", { name: "Ältere Einträge zeigen" })).toBeDisabled();
  await fits(a.page, "dialog.audit");
  await a.page.screenshot({ path: `${SCREENS}/74-audit-log-narrow-de.png` });
  await a.context.close();
});

const DAY = 24 * 60 * 60 * 1000;
const backup = { configured: true, lastGood: Date.now() - DAY, failure: null, unreadable: [], warning: null };

test("a backup that failed is a notice that stays, with the reason and what to do (170)", async ({ browser }) => {
  const status = {
    backup: {
      ...backup,
      lastGood: Date.now() - 3 * DAY,
      failure: { time: Date.now() - DAY / 24, message: "not enough disk space: 12 MB free, a backup can take 190 MB <b>now</b>" },
      warning: "failed",
    },
    auditLost: null,
  };
  const a = await windowFor(browser, ADMIN, { status });
  const notice = a.page.locator("#notices .notice");
  await expect(notice).toContainText("The last backup of this server failed. The last good backup is from");
  await a.page.screenshot({ path: `${SCREENS}/170-backup-notice.png` });
  // Coming back to the window neither asks again within the hour nor shows it twice.
  await a.page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await notice.getByRole("button", { name: "What to do…" }).click();
  const dlg = a.page.locator("dialog.server-status");
  await expect(dlg).toContainText("12 MB free, a backup can take 190 MB <b>now</b>");
  await expect(dlg).toContainText("Often the disk is full");
  await expect(dlg).toContainText("docker compose exec beam /app/beam-server backup");
  await a.page.screenshot({ path: `${SCREENS}/170-server-status.png` });
  await dlg.getByRole("button", { name: "Close" }).click();
  await expect(notice).toHaveCount(1);
  expect(a.asked).toHaveLength(2);
  await notice.getByRole("button", { name: "Close" }).click();
  await expect(notice).toHaveCount(0);
  await a.context.close();

  const g = await windowFor(browser, ADMIN, { status, lang: "de", width: 420 });
  await expect(g.page.locator("#notices .notice")).toContainText("Die letzte Sicherung dieses Servers ist fehlgeschlagen.");
  await g.page.locator("#notices .notice").getByRole("button", { name: "Was zu tun ist…" }).click();
  await fits(g.page, "dialog.server-status");
  await g.page.screenshot({ path: `${SCREENS}/170-server-status-narrow-de.png` });
  await g.context.close();
});

test("old and incomplete backups and a gap in the audit log are said (170)", async ({ browser }) => {
  for (const [status, text] of [
    [{ backup: { ...backup, lastGood: null, warning: "old" }, auditLost: null }, "are behind. There is no good backup yet."],
    [{ backup: { ...backup, unreadable: ["Broken"], warning: "unreadable" }, auditLost: null }, "is not complete"],
    [{ backup, auditLost: Date.now() }, "The audit log has a gap"],
  ] as const) {
    const a = await windowFor(browser, ADMIN, { status });
    await expect(a.page.locator("#notices .notice")).toContainText(text);
    await a.context.close();
  }
});

test("a good state is no notice, and nobody but administrators hears of any (170)", async ({ browser }) => {
  const good = await windowFor(browser, ADMIN, { status: { backup, auditLost: null } });
  await accountMenu(good.page, "Server Status…");
  await expect(good.page.locator("dialog.server-status")).toContainText("Every entry since the start of the server was written.");
  await expect(good.page.locator("dialog.server-status .bad")).toHaveCount(0);
  await expect(good.page.locator("#notices .notice")).toHaveCount(0);
  await good.context.close();

  // The real answer of a server that makes none.
  const none = await windowFor(browser, ADMIN);
  await accountMenu(none.page, "Server Status…");
  await expect(none.page.locator("dialog.server-status")).toContainText("This server makes no backups of its own.");
  await none.context.close();

  // Nobody else hears of it, and their browser does not even ask.
  const anna = await windowFor(browser, ANNA);
  await anna.page.click("#account-menu");
  await expect(anna.page.locator('.menu [role="menuitem"]', { hasText: "Access Tokens…" })).toHaveCount(1);
  await expect(anna.page.locator('.menu [role="menuitem"]', { hasText: /Audit Log|Server Status/ })).toHaveCount(0);
  expect(anna.asked).toEqual([]);
  expect((await anna.context.request.get(`${SERVER}/api/status`)).status()).toBe(403);
  await anna.context.close();
});
