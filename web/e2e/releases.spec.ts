// Releases tab (story 56): a state is kept, work goes on, and the state is looked at, compared, exported,
// restored and deleted; it is still there after a reload and after opening the file again. A full or
// blocked storage, hostile names, a shared model, German, a narrow window. The rules without a browser:
// unit/releases.test.mjs; going back to a state: crates/archimate-core/tests/releases.rs.
import fs from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";
import { ANNA, MockServer, peer, presence } from "./collab-mock";

const SCREENS = "test-results/screens";
const FIXTURES = "../tests/fixtures";
const BASIC = `${FIXTURES}/basic.archimate`;

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const panel = (page: Page) => page.locator("#releases");
const action = (page: Page, name: string) => panel(page).locator(`[data-action="${name}"]`);
const rows = (page: Page) => panel(page).locator(".rel-row");
const status = (page: Page) => panel(page).locator(".q-status");
const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const openTab = (page: Page) => page.locator('#bottom-tabs [data-tab="releases"]').click();
const newDialog = (page: Page) => page.locator("dialog.release-dialog");
const viewer = (page: Page) => page.locator("dialog.release-viewer");

interface Fields {
  name?: string;
  version?: string;
  status?: string;
  notes?: string;
}

async function fill(page: Page, fields: Fields) {
  const dlg = newDialog(page);
  if (fields.name !== undefined) await dlg.locator('[name="name"]').fill(fields.name);
  if (fields.version !== undefined) await dlg.locator('[name="version"]').fill(fields.version);
  if (fields.status !== undefined) await dlg.locator('[name="status"]').selectOption(fields.status);
  if (fields.notes !== undefined) await dlg.locator('[name="notes"]').fill(fields.notes);
}

async function release(page: Page, fields: Fields) {
  await openTab(page);
  await action(page, "new-release").click();
  await fill(page, fields);
  await newDialog(page).locator("button.primary").click();
  await expect(newDialog(page)).toHaveCount(0);
  await expect(panel(page)).not.toHaveAttribute("aria-busy", "true");
}

async function rename(page: Page, from: string, to: string) {
  await node(page, from).first().click();
  await page.locator('#bottom-tabs [data-tab="inspector"]').click();
  const input = page.locator('#inspector [data-field="name"]');
  await input.fill(to);
  await input.press("Enter");
  await expect(node(page, to).first()).toBeVisible();
}

async function downloaded(page: Page, click: () => Promise<void>) {
  const [download] = await Promise.all([page.waitForEvent("download"), click()]);
  return { name: download.suggestedFilename(), bytes: await fs.readFile(await download.path()) };
}

test("a release is kept, looked at, compared, exported, restored and deleted; it survives reload and reopening", async ({ page }) => {
  // The whole life of a release: long on a busy machine.
  test.setTimeout(60_000);
  await loadSample(page);
  const before = (await downloaded(page, () => page.click("#save"))).bytes;
  await openTab(page);
  await expect(panel(page).locator(".rel-where")).toContainText("Releases are kept in this browser only.");
  await expect(panel(page).locator(".cmp-body")).toBeHidden();
  await page.screenshot({ path: `${SCREENS}/56-start.png` });

  await action(page, "new-release").click();
  await expect(newDialog(page).locator('[name="name"]')).toBeFocused();
  // Without a name nothing happens.
  await newDialog(page).locator("button.primary").click();
  await expect(newDialog(page)).toBeVisible();
  await expect(newDialog(page).locator('[name="version"]')).toHaveValue("1.0");
  await fill(page, { name: "Target 2027", notes: "Architecture board\nwith two conditions" });
  await page.screenshot({ path: `${SCREENS}/56-new.png` });
  await newDialog(page).locator('[name="name"]').press("Enter");
  await expect(rows(page)).toHaveText([/^Target 20271\.0Draft · /]);
  await expect(status(page)).toHaveText("Release “Target 2027 1.0” is kept in this browser.");

  // Status and notes can change; the statuses stay listed.
  await action(page, "edit").click();
  await newDialog(page).locator('[name="status"]').selectOption("approved");
  await newDialog(page).locator("button.primary").click();
  await expect(rows(page)).toHaveText([/Approved · /]);
  await expect(panel(page).locator(".rel-facts dd").first()).toHaveText(/^Draft \(.+\) → Approved \(.+\)$/);
  await expect(panel(page).locator(".rel-facts")).toContainText("13 elements, 9 relationships, 2 views");
  await expect(panel(page).locator(".rel-facts")).toContainText("with two conditions");

  // Work goes on, and there is a second release; its version is offered.
  await rename(page, "Customer", "Client");
  await openTab(page);
  await action(page, "new-release").click();
  await expect(newDialog(page).locator('[name="version"]')).toHaveValue("1.1");
  await newDialog(page).locator('[name="version"]').fill("1.0");
  await newDialog(page).locator("button.primary").click();
  await expect(newDialog(page), "name and version are taken").toBeVisible();
  await newDialog(page).locator('[name="version"]').fill("1.1");
  await newDialog(page).locator("button.primary").click();
  await expect(rows(page)).toHaveCount(2);
  await page.screenshot({ path: `${SCREENS}/56-list.png` });

  // A reload, and the file opened again as another working copy: the releases belong to the model.
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "1");
  await page.reload();
  await expect(node(page, "Client").first()).toBeVisible();
  await openTab(page);
  await expect(rows(page)).toHaveCount(2);
  await rows(page).filter({ hasText: "1.0" }).click();

  // Read-only.
  await action(page, "open").click();
  await expect(viewer(page).locator("h3")).toHaveText("Target 2027 1.0");
  await expect(viewer(page).locator('.rel-canvas g.node[data-name="Customer"]').first()).toBeVisible();
  await viewer(page).locator('.rel-canvas g.node[data-name="Customer"]').first().click();
  await expect(viewer(page).locator(".rel-object")).toHaveText("Customer Business Actor");
  await expect(viewer(page).locator(".rel-details")).toContainText("Line one");
  await expect(viewer(page).locator(".handle:visible")).toHaveCount(0);
  await viewer(page).locator(".rel-side input").fill("customer");
  await expect(viewer(page).locator(".rel-list .item").first()).toContainText("Customer");
  // An icon that was not fitted to its row shows nothing.
  await expect(viewer(page).locator(".rel-list .item svg.icon").first()).toHaveAttribute("viewBox", /\d/);
  await page.screenshot({ path: `${SCREENS}/56-open.png` });
  await viewer(page).locator("button.primary").click();
  await expect(viewer(page)).toHaveCount(0);
  await expect(node(page, "Client").first()).toBeVisible();

  // Compared with now, in the Compare tab.
  await action(page, "compare").click();
  await expect(page.locator("#compare .cmp-side").first()).toHaveText("Before: release Target 2027 1.0");
  await expect(page.locator("#compare .cmp-fields tbody tr")).toHaveText(["NameCustomerClient"]);
  await page.screenshot({ path: `${SCREENS}/56-compare.png` });

  // The export is the file as it was saved then, byte for byte.
  await openTab(page);
  const file = await downloaded(page, () => action(page, "export").click());
  expect(file.name).toBe("basic-Target 2027 1.0.archimate");
  expect(file.bytes.equals(before)).toBe(true);

  // Back to it, as one step.
  await action(page, "restore").click();
  await expect(status(page)).toHaveText("The model is back at “Target 2027 1.0”. Undo takes this back.");
  await expect(node(page, "Customer").first()).toBeVisible();
  expect((await downloaded(page, () => page.click("#save"))).bytes.equals(before)).toBe(true);
  await action(page, "restore").click();
  await expect(status(page)).toHaveText("The model is as in “Target 2027 1.0” already.");
  await page.screenshot({ path: `${SCREENS}/56-restored.png` });
  await page.click("#undo");
  await expect(node(page, "Client").first()).toBeVisible();

  // Deleted only after a question.
  await action(page, "delete").click();
  const question = page.locator("dialog.release-delete");
  await expect(question).toContainText("Delete the release “Target 2027 1.0”?");
  await page.screenshot({ path: `${SCREENS}/56-delete.png` });
  await question.locator("button", { hasText: "Cancel" }).click();
  await expect(rows(page)).toHaveCount(2);
  await action(page, "delete").click();
  await question.locator("button", { hasText: "Delete" }).click();
  await expect(rows(page)).toHaveText([/1\.1/]);

  // Another model has none; the file opened again has its own.
  page.on("dialog", (d) => void d.accept());
  await page.click("#new-model");
  await expect(rows(page)).toHaveCount(0);
  await page.setInputFiles("#file", BASIC);
  await expect(rows(page)).toHaveCount(1);
});

test("a model with images: they are in the release, in its export and back after a restore", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", `${FIXTURES}/expected/figure-images.archimate`);
  const images = page.locator("#canvas svg image");
  await expect(images.first()).toBeAttached();
  const shown = await images.count();
  await release(page, { name: "With images" });
  const kept = await downloaded(page, () => action(page, "export").click());
  expect(kept.bytes.subarray(0, 2).toString()).toBe("PK");

  // The view goes, and comes back with its images.
  await page.locator("#canvas").click({ position: { x: 5, y: 5 } });
  await page.locator("#tree .item.view").first().click({ button: "right" });
  await page
    .locator(".menu button", { hasText: /^Delete/ })
    .first()
    .click();
  await page.locator("dialog.delete-dialog button", { hasText: "Yes" }).click();
  await expect(page.locator("#undo")).toBeEnabled();
  await openTab(page);
  await action(page, "open").click();
  await expect(viewer(page).locator(".rel-canvas svg image")).toHaveCount(shown);
  expect(await viewer(page).locator(".rel-canvas svg image").first().getAttribute("href")).toMatch(/^blob:/);
  await page.screenshot({ path: `${SCREENS}/56-images.png` });
  await viewer(page).locator("button.primary").click();
  await action(page, "restore").click();
  await expect(status(page)).toContainText("is back at");
  expect((await downloaded(page, () => page.click("#save"))).bytes.equals(kept.bytes)).toBe(true);
});

test("a full storage: said, nothing lost, the state can be saved as a file", async ({ page }) => {
  await page.addInitScript(() => {
    const add = Object.getOwnPropertyDescriptor(IDBObjectStore.prototype, "add")!.value as (...args: unknown[]) => IDBRequest;
    IDBObjectStore.prototype.add = function (this: IDBObjectStore, ...args: unknown[]) {
      // The record about the release is written already: it must not stay without its file.
      if (this.name === "files" && (window as unknown as { storageFull?: boolean }).storageFull)
        throw new DOMException("The quota has been exceeded.", "QuotaExceededError");
      return add.apply(this, args);
    };
  });
  const full = (on: boolean) => page.evaluate((v) => ((window as unknown as { storageFull?: boolean }).storageFull = v), on);
  await loadSample(page);
  await release(page, { name: "First" });
  await full(true);
  await action(page, "new-release").click();
  await fill(page, { name: "Second", version: "2", notes: "typed with care" });
  await newDialog(page).locator("button.primary").click();
  const failed = page.locator("dialog.release-failed");
  await expect(failed).toContainText("The browser's storage is full.");
  await page.screenshot({ path: `${SCREENS}/56-storage-full.png` });
  const file = await downloaded(page, () => failed.locator("button.primary").click());
  expect(file.name).toBe("basic-Second 2.archimate");
  expect(file.bytes.toString()).toContain('name="Fixture Basic"');
  await expect(rows(page)).toHaveText([/^First/]);

  // What was typed is there again once there is room.
  await full(false);
  await action(page, "new-release").click();
  await expect(newDialog(page).locator('[name="notes"]')).toHaveValue("typed with care");
  await newDialog(page).locator("button.primary").click();
  await expect(rows(page)).toHaveText([/^Second/, /^First/]);
});

test("a blocked storage: said in the tab, and Beam works on", async ({ page }) => {
  await page.addInitScript(() => {
    const open = Object.getOwnPropertyDescriptor(IDBFactory.prototype, "open")!.value as (...args: unknown[]) => IDBOpenDBRequest;
    IDBFactory.prototype.open = function (this: IDBFactory, ...args: unknown[]) {
      if (args[0] === "beam-releases") throw new DOMException("The operation is insecure.", "SecurityError");
      return open.apply(this, args);
    };
  });
  await loadSample(page);
  await openTab(page);
  await expect(panel(page).locator(".q-error")).toHaveText("The browser's storage for releases cannot be used: The operation is insecure.");
  await action(page, "new-release").click();
  await fill(page, { name: "A" });
  await newDialog(page).locator("button.primary").click();
  await page.locator("dialog.release-failed button", { hasText: "Close" }).click();
  await rename(page, "Customer", "Client");
});

test("deleted in another tab: said, and gone from the list", async ({ page, context }) => {
  await loadSample(page);
  await release(page, { name: "A" });
  const other = await context.newPage();
  await other.goto("/");
  await expect(other.locator("#status")).toHaveText("Ready.");
  await other.click("#sample");
  await openTab(other);
  await expect(rows(other)).toHaveCount(1);
  await action(other, "delete").click();
  await other.locator("dialog.release-delete button", { hasText: "Delete" }).click();
  await expect(rows(other)).toHaveCount(0);
  await action(page, "export").click();
  await expect(panel(page).locator(".q-error")).toContainText("This release is not there any more");
  await expect(rows(page)).toHaveCount(0);
});

test("hostile names in the release and in its model stay texts", async ({ page }) => {
  const evil = '"><img src=x onerror="window.hacked=1">';
  const xml = (await fs.readFile(BASIC, "utf8"))
    .replace('name="Customer"', 'name="&quot;&gt;&lt;img src=x onerror=&quot;window.hacked=1&quot;&gt;"')
    .replace('name="Fixture Basic"', 'name="&lt;script&gt;window.hacked=1&lt;/script&gt;"')
    .replaceAll(/<documentation>[^<]*/g, "<documentation>&lt;img src=x onerror=&quot;window.hacked=1&quot;&gt;");
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", { name: "<b>evil.archimate", mimeType: "application/xml", buffer: Buffer.from(xml) });
  await release(page, { name: `${evil}/../x`, version: "<i>1</i>", notes: evil });
  await expect(rows(page).locator(".rel-name")).toHaveText(`${evil}/../x`);
  await expect(panel(page).locator("img, i, b, script")).toHaveCount(0);
  const file = await downloaded(page, () => action(page, "export").click());
  expect(file.name).not.toMatch(/[<>"/\\]/);
  await action(page, "open").click();
  await viewer(page).locator(".rel-side input").fill("onerror");
  await expect(viewer(page).locator(".rel-list .item").first()).toContainText("onerror");
  await viewer(page).locator(".rel-list .item").first().click();
  await expect(viewer(page).locator(".rel-details")).toContainText("onerror");
  await expect(viewer(page).locator("img, script, [onerror]")).toHaveCount(0);
  await viewer(page).locator("button.primary").click();
  await rename(page, "Buyer", "Purchaser");
  await openTab(page);
  await action(page, "restore").click();
  await expect(status(page)).toContainText("is back at");
  await page.locator('#bottom-tabs [data-tab="history"]').click();
  await expect(page.locator("#history img, #history i")).toHaveCount(0);
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
});

test("a shared model: releases for everyone do not exist yet, and the tab says so", async ({ page }) => {
  await loadSample(page);
  await release(page, { name: "Mine" });
  const server = new MockServer(page, { you: peer("s-me", "u-vera", "Vera", "#2563eb", "editor"), peers: [{ peer: ANNA, presence: presence({}) }] });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await openTab(page);
  await expect(panel(page).locator(".rel-where")).toContainText("Releases that everyone on it can see do not exist yet.");
  await expect(action(page, "new-release")).toBeHidden();
  // The own one from before is not hidden, but nobody's work is set back with it.
  await expect(rows(page)).toHaveText([/^Mine/]);
  await expect(action(page, "restore")).toHaveCount(0);
  await action(page, "compare").click();
  await expect(page.locator("#compare .cmp-equal")).toBeVisible();
  await openTab(page);
  await page.screenshot({ path: `${SCREENS}/56-shared.png` });
});

test("German, a tab and dialogs 400 pixels wide: everything is reached, nothing to the side", async ({ page }) => {
  await loadSample(page);
  await release(page, { name: "Zielarchitektur 2027 für alle Fachbereiche und Töchter", status: "approved", notes: "Beschluss des Architekturboards" });
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "0");
  await page.locator("#language").selectOption("de");
  await expect(node(page, "Customer").first()).toBeVisible();
  await openTab(page);
  await expect(rows(page)).toHaveText([/Freigegeben · /]);
  await action(page, "restore").click();
  await expect(status(page)).toContainText("Das Modell ist schon wie in");
  await page.screenshot({ path: `${SCREENS}/56-german.png` });

  // Beside the tree and the palette the tab has 400 pixels.
  await page.setViewportSize({ width: 890, height: 800 });
  expect((await panel(page).boundingBox())!.width).toBeLessThanOrEqual(410);
  const sideways = (selector: string) => page.locator(selector).evaluate((e) => e.scrollWidth - e.clientWidth);
  expect(await sideways("#releases")).toBeLessThanOrEqual(0);
  for (const name of ["open", "compare", "export", "restore", "edit", "delete"]) {
    await action(page, name).scrollIntoViewIfNeeded();
    await expect(action(page, name)).toBeInViewport();
  }
  await page.screenshot({ path: `${SCREENS}/56-narrow.png` });

  // The workbench needs more than that, the dialogs do not.
  await action(page, "new-release").click();
  await page.setViewportSize({ width: 400, height: 800 });
  expect(await sideways("dialog.release-dialog")).toBeLessThanOrEqual(0);
  await page.screenshot({ path: `${SCREENS}/56-narrow-new.png` });
  await newDialog(page).locator("button", { hasText: "Abbrechen" }).click();
  await page.setViewportSize({ width: 890, height: 800 });
  await action(page, "open").click();
  await expect(viewer(page).locator(".rel-canvas svg")).toBeVisible();
  await page.setViewportSize({ width: 400, height: 800 });
  expect(await sideways("dialog.release-viewer")).toBeLessThanOrEqual(0);
  const [details, close] = [(await viewer(page).locator(".rel-details").boundingBox())!, (await viewer(page).locator("button.primary").boundingBox())!];
  expect(details.y + details.height).toBeLessThanOrEqual(close.y);
  expect(close.y + close.height).toBeLessThanOrEqual(800);
  await page.screenshot({ path: `${SCREENS}/56-narrow-open.png` });
});

test("keys in the tab belong to the tab", async ({ page }) => {
  await loadSample(page);
  await release(page, { name: "A" });
  await node(page, "Customer").first().click();
  await rows(page).first().focus();
  await page.keyboard.press("Delete");
  await expect(node(page, "Customer").first()).toBeVisible();
  await expect(page.locator("#undo")).toBeDisabled();
  // Undo still works from here.
  await page.keyboard.press("Tab");
  await expect(panel(page).locator(".cmp-detail")).toBeFocused();
});
