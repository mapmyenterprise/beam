// Import and export through the UI. The formats are oracle-tested against real Archi in Rust
// (crates/archimate-core/tests/exchange_*.rs); here the menus, dialogs and files are exercised,
// and the CSV download is compared with Archi's own export byte for byte.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const EXCHANGE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/exchange");

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

async function counts(page: Page) {
  const text = (await page.locator("#status").textContent()) ?? "";
  const m = text.match(/(\d+) elements, (\d+) relationships, (\d+) views/);
  return { elements: Number(m?.[1]), relationships: Number(m?.[2]), views: Number(m?.[3]) };
}

async function menuCommand(page: Page, menu: "import" | "export", label: string) {
  await page.click(`#${menu}-menu`);
  await page.locator(".menu").getByRole("menuitem", { name: label }).click();
}

/** Run a command that opens a file chooser, and answer it with `files`. */
async function withFiles(page: Page, files: string[], action: () => Promise<void>) {
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), action()]);
  await chooser.setFiles(files);
}

test("export to CSV downloads Archi's three files, byte-identical", async ({ page }) => {
  await loadSample(page);
  await menuCommand(page, "export", "Model to CSV…");
  const dlg = page.locator("dialog.csv-export-dialog");
  await expect(dlg).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/20-csv-export-dialog.png` });
  const downloads: Promise<import("@playwright/test").Download>[] = [];
  page.on("download", (d) => downloads.push(Promise.resolve(d)));
  await dlg.getByRole("button", { name: "Export" }).click();
  await expect.poll(() => downloads.length).toBe(3);
  for (const d of await Promise.all(downloads)) {
    const name = d.suggestedFilename();
    const got = await fs.readFile((await d.path())!, "utf8");
    const want = await fs.readFile(path.join(EXCHANGE, "basic-csv", name), "utf8");
    expect(got, name).toBe(want);
  }
});

test("import CSV into the open model: one undo step, status shown", async ({ page }) => {
  await loadSample(page);
  const dir = path.join(EXCHANGE, "csv-update");
  await withFiles(page, ["elements.csv", "relations.csv", "properties.csv"].map((f) => path.join(dir, f)), () => menuCommand(page, "import", "CSV into this Model…"));
  const status = page.locator("dialog.status-dialog");
  await expect(status).toBeVisible();
  await expect(status).toContainText("Element added: 'Billing App'");
  await page.screenshot({ path: `${SCREENS}/21-csv-import-status.png` });
  await status.getByRole("button", { name: "OK" }).click();
  expect(await counts(page)).toEqual({ elements: 14, relationships: 10, views: 2 });
  await expect(page.locator("#tree")).toContainText("Customer (updated)");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Import CSV (Ctrl+Z)");
  await page.keyboard.press("Control+z");
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9, views: 2 });
});

test("broken CSV shows Archi's error and changes nothing", async ({ page }) => {
  await loadSample(page);
  await withFiles(page, [path.join(EXCHANGE, "csv-broken-type", "elements.csv")], () => menuCommand(page, "import", "CSV into this Model…"));
  const err = page.locator("dialog.error-dialog");
  await expect(err).toContainText("Type should be of ArchiMate element type");
  await err.getByRole("button", { name: "OK" }).click();
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9, views: 2 });
  await expect(page.locator("#undo")).toBeDisabled();
});

test("CSV as a new model", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  const dir = path.join(EXCHANGE, "basic-csv");
  await withFiles(page, ["elements.csv", "relations.csv", "properties.csv"].map((f) => path.join(dir, f)), () => menuCommand(page, "import", "CSV as New Model…"));
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 0 views");
});

test("merge another model: new objects added, existing kept, one undo step", async ({ page }) => {
  await loadSample(page);
  await withFiles(page, [path.join(EXCHANGE, "merge-source.archimate")], () => menuCommand(page, "import", "Model into this Model (merge)…"));
  const opts = page.locator("dialog.merge-dialog");
  await expect(opts).toBeVisible();
  await expect(opts.getByLabel("Update model information and top-level folders")).toBeDisabled();
  await page.screenshot({ path: `${SCREENS}/22-merge-dialog.png` });
  await opts.getByRole("button", { name: "Import" }).click();
  const status = page.locator("dialog.status-dialog");
  await expect(status).toContainText("[Info] Element added: 'Payment Gateway'");
  await expect(status).toContainText("[Info] Element not updated: 'Order API'");
  await status.getByRole("button", { name: "OK" }).click();
  expect(await counts(page)).toEqual({ elements: 14, relationships: 10, views: 3 });
  await expect(page.locator("#tree")).toContainText("Payments View");
  await expect(page.locator("#tree")).toContainText("Order Service"); // not updated without "update"
  await page.keyboard.press("Control+z");
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9, views: 2 });
});

test("merge with update overwrites existing objects", async ({ page }) => {
  await loadSample(page);
  await withFiles(page, [path.join(EXCHANGE, "merge-source.archimate")], () => menuCommand(page, "import", "Model into this Model (merge)…"));
  const opts = page.locator("dialog.merge-dialog");
  await opts.getByLabel("Update existing objects and folders").check();
  await opts.getByRole("button", { name: "Import" }).click();
  await page.locator("dialog.status-dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.locator("#tree")).toContainText("Order API");
});

test("new empty model; import and export are in every context menu", async ({ page }) => {
  await page.goto("/");
  await page.click("#new-model");
  await expect(page.locator("#status")).toContainText("(new model) — 0 elements, 0 relationships, 0 views");
  await page.locator("header").click({ button: "right", position: { x: 900, y: 20 } });
  await page.locator(".menu").getByRole("menuitem", { name: /^Import/ }).hover();
  const sub = page.locator('.menu[data-level="1"]');
  await expect(sub.getByRole("menuitem", { name: "CSV into this Model…" })).toBeVisible();
  await expect(sub.getByRole("menuitem", { name: "Model into this Model (merge)…" })).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/23-import-submenu.png` });
});

for (const [folders, expected] of [[false, "basic.xml"], [true, "basic-folders.xml"]] as const) {
  test(`export to Open Exchange${folders ? " with folders" : ""} is byte-identical to Archi's`, async ({ page }) => {
    await loadSample(page);
    await menuCommand(page, "export", "Model to Open Exchange File…");
    const dlg = page.locator("dialog.oef-export-dialog");
    if (folders) await dlg.getByLabel("Include folders (organizations)").check();
    const [download] = await Promise.all([page.waitForEvent("download"), dlg.getByRole("button", { name: "Export" }).click()]);
    expect(download.suggestedFilename()).toBe("basic.xml");
    const got = await fs.readFile((await download.path())!, "utf8");
    expect(got).toBe(await fs.readFile(path.join(EXCHANGE, expected), "utf8"));
  });
}

test("import an Open Exchange file as a new model", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  // The same model loaded directly, for comparison.
  await page.setInputFiles("#file", path.join(EXCHANGE, "../notation.archimate"));
  await expect(page.locator("#status")).toContainText("Fixture Notation");
  const direct = await counts(page);
  await withFiles(page, [path.join(EXCHANGE, "notation-folders.xml")], () => menuCommand(page, "import", "Open Exchange File…"));
  await expect(page.locator("#status")).toContainText("Fixture Notation");
  expect(await counts(page)).toEqual(direct);
  expect(direct.views).toBe(4);
  await page.locator("#tree .item.view", { hasText: "Elements type 1" }).click();
  await page.screenshot({ path: `${SCREENS}/24-oef-import.png` });
});

test("a file that is not Open Exchange gets Archi's error", async ({ page }) => {
  await loadSample(page);
  await withFiles(page, [path.join(EXCHANGE, "merge-source.archimate")], () => menuCommand(page, "import", "Open Exchange File…"));
  await expect(page.locator("dialog.error-dialog")).toContainText("cvc-elt.1.a");
});
