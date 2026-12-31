// Autosave and recent models (backlog 52): a crashed tab loses at most what was not written yet
// (REL-2), a reload and a language switch open the model again with its tabs and undo steps, two
// tabs never write the same copy (REL-5), a full storage stops autosave with a message (REL-6).
// The journal and restore logic itself: unit/autosave.test.mjs and crates/archimate-core/tests/restore.rs.
import { readFile } from "node:fs/promises";
import { expect, test, type Browser, type Page } from "./test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
const tabLabels = (page: Page) => page.locator(".editor-pane:not([hidden]) .tab .tab-label").allTextContents();
const menuItem = (page: Page, text: string) => page.locator(".menu button", { hasText: text });

async function rename(page: Page, from: string, to: string) {
  await node(page, from).click();
  const name = page.locator('#inspector [data-field="name"]');
  await name.fill(to);
  await name.press("Enter");
  await expect(node(page, to)).toHaveCount(1);
}

/** Autosave has written the model up to `version`; REL-2 allows 5 s from the change (not measured in Firefox, see playwright.config.ts). */
const autosaved = (page: Page, version: number) =>
  expect(page.locator("#autosave")).toHaveAttribute("data-version", String(version), {
    timeout: page.context().browser()?.browserType().name() === "firefox" ? 45_000 : 5000,
  });

/**
 * End the page's renderer process at once, as a crash does: no pagehide, no last write. Not with CDP's
 * `Page.crash` (story 148): for a crash, Windows first writes an error report and keeps the process
 * until that is done, up to 30 s on a busy machine. The browser of this worker has no other page open.
 */
async function crash(page: Page, browser: Browser) {
  const crashed = page.waitForEvent("crash");
  const session = await browser.newBrowserCDPSession();
  const { processInfo } = await session.send("SystemInfo.getProcessInfo");
  for (const p of processInfo) if (p.type === "renderer") process.kill(p.id, "SIGKILL");
  await crashed;
}

async function savedXml(page: Page) {
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  return readFile(await download.path(), "utf8");
}

test("a crashed tab loses nothing autosaved: a new tab offers it, with its undo steps", async ({ page, context, browser, browserName }) => {
  await loadSample(page);
  await rename(page, "Customer", "Client");
  await rename(page, "Buyer", "Purchaser");
  await autosaved(page, 2);
  if (browserName === "chromium") await crash(page, browser);
  else await page.close({ runBeforeUnload: false });

  const again = await context.newPage();
  await again.goto("/");
  const offer = again.locator("dialog.restore-dialog");
  await expect(offer).toContainText("Beam kept unsaved changes to basic.archimate in this browser");
  await again.screenshot({ path: `${SCREENS}/a1-restore-offer-${browserName}.png` });
  await offer.getByRole("button", { name: "Restore" }).click();
  await expect(again.locator("#status")).toHaveText("Restored basic.archimate");
  await expect(node(again, "Client")).toHaveCount(1);
  await expect(node(again, "Purchaser")).toHaveCount(1);
  await expect(again).toHaveTitle("• basic.archimate — Beam EA");
  await expect(again.locator("#undo")).toHaveAttribute("title", "Undo Rename (Ctrl+Z)");
  await again.click("#undo");
  await expect(node(again, "Buyer")).toHaveCount(1);
  await again.click("#redo");
  const xml = await savedXml(again);
  expect(xml).toContain('name="Client"');
  expect(xml).toContain('name="Purchaser"');
});

test("a reload opens the model again with its tabs and undo steps; so does a language switch", async ({ page }) => {
  await loadSample(page);
  await treeItem(page, "Second View").click();
  await treeItem(page, "Main View").click();
  await page.click("#zoom-in");
  await rename(page, "Customer", "Client");
  await autosaved(page, 1);
  const before = await tabLabels(page);
  expect(before).toEqual(["Main View", "Second View", "Visualiser"]);

  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
  await expect(page.locator("dialog.restore-dialog")).toHaveCount(0);
  expect(await tabLabels(page)).toEqual(before);
  await expect(page.locator(".tab.active .tab-label")).toHaveText("Main View");
  await expect(page.locator("#zoom-level")).toHaveText("150%");
  await expect(node(page, "Client")).toHaveCount(1);
  await expect(page).toHaveTitle("• basic.archimate — Beam EA");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Rename (Ctrl+Z)");

  // Saved, then reloaded: not dirty any more.
  await savedXml(page);
  await autosaved(page, 1);
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
  await expect(page).toHaveTitle("basic.archimate — Beam EA");

  // Switching the language reloads the page; the model stays.
  await page.locator("#language").selectOption("de");
  await expect(page.locator("#status")).toHaveText("basic.archimate wiederhergestellt");
  await expect(node(page, "Client")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/a2-restored-after-language-switch.png` });
  await page.locator("#language").selectOption("en");
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
});

test("two tabs never write the same copy; it opens elsewhere once its tab is closed", async ({ page, context }) => {
  await loadSample(page);
  await rename(page, "Customer", "Client");
  await autosaved(page, 1);
  const copy = await page.evaluate(() => sessionStorage.getItem("beam.copy"));
  expect(copy).toBeTruthy();

  // A duplicated tab brings the same sessionStorage: it must not take the copy over.
  const twin = await context.newPage();
  await twin.addInitScript((id) => sessionStorage.setItem("beam.copy", id), copy!);
  await twin.goto("/");
  await expect(twin.locator("#hint")).toHaveText("This model is open in another tab.", { timeout: 8000 });
  await expect(twin.locator("#save")).toBeDisabled();
  await expect(twin.locator("dialog.restore-dialog")).toHaveCount(0);
  await twin.click("#recent-menu");
  const entry = menuItem(twin, "basic.archimate — Fixture Basic");
  await expect(entry).toContainText("(open in another tab)");
  await expect(entry).toBeDisabled();
  await twin.keyboard.press("Escape");

  // The first tab goes on writing it.
  await rename(page, "Buyer", "Purchaser");
  await autosaved(page, 2);
  await page.close();

  // The browser lets go of the closed tab's lock a moment later; the menu shows the state when it opens.
  await expect(async () => {
    await twin.keyboard.press("Escape");
    await twin.click("#recent-menu");
    await expect(menuItem(twin, "basic.archimate — Fixture Basic")).toBeEnabled({ timeout: 500 });
  }).toPass({ timeout: 10_000 });
  await menuItem(twin, "basic.archimate — Fixture Basic").click();
  await expect(twin.locator("#status")).toHaveText("Restored basic.archimate");
  await expect(node(twin, "Purchaser")).toHaveCount(1);
});

test("a full storage stops autosave with a message; Save still works", async ({ page }) => {
  await page.addInitScript(() => {
    const put = Object.getOwnPropertyDescriptor(IDBObjectStore.prototype, "put")!.value as (...args: unknown[]) => IDBRequest;
    IDBObjectStore.prototype.put = function (this: IDBObjectStore, ...args: unknown[]) {
      if ((window as unknown as { storageFull?: boolean }).storageFull) throw new DOMException("The quota has been exceeded.", "QuotaExceededError");
      return put.apply(this, args);
    };
  });
  await loadSample(page);
  await autosaved(page, 0);
  await page.evaluate(() => ((window as unknown as { storageFull?: boolean }).storageFull = true));
  await rename(page, "Customer", "Client");
  const message = page.locator("dialog.autosave-failed");
  await expect(message).toContainText("Browser storage is full");
  await expect(message).toContainText("Save the model as a file to keep them.");
  await page.screenshot({ path: `${SCREENS}/a3-storage-full.png` });
  await message.getByRole("button", { name: "OK" }).click();
  await expect(page.locator("#autosave")).toHaveText("Autosave stopped");
  expect(await savedXml(page)).toContain('name="Client"');
});

test("Recent lists the models kept in this browser; one opens again with its changes; Clear List", async ({ page }) => {
  page.on("dialog", (d) => void d.accept());
  await loadSample(page);
  await rename(page, "Customer", "Client");
  await autosaved(page, 1);
  await page.click("#new-model");
  await expect(page).toHaveTitle("new model.archimate — Beam EA");

  await page.click("#recent-menu");
  await expect(menuItem(page, "new model.archimate — (new model)")).toHaveAttribute("aria-checked", "true");
  const kept = menuItem(page, "basic.archimate — Fixture Basic");
  await expect(kept).toContainText("unsaved");
  await page.screenshot({ path: `${SCREENS}/a4-recent-menu.png` });
  await kept.click();
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
  await expect(node(page, "Client")).toHaveCount(1);

  await page.click("#recent-menu");
  await menuItem(page, "Clear List…").click();
  await expect(page.locator("#status")).toHaveText("Removed 1 kept models");
  await page.click("#recent-menu");
  await expect(page.locator(".menu button[role=menuitemcheckbox]")).toHaveCount(1);
});
