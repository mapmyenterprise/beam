// Change history per object (backlog 24): the History tab lists who changed the inspected object
// and when, field by field with before and after; a value can be set back; a view shows the
// changes to its figures and can be shown as it was; the history survives a reload (autosave
// keeps the whole journal) and can be saved as JSON. The history itself: crates/archimate-core/tests/history.rs.
import { readFile } from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
const history = (page: Page) => page.locator("#history");
const rows = (page: Page) => history(page).locator("tr:not(.hist-entry)");
const bottomTab = (page: Page, tab: "inspector" | "history") => page.locator(`#bottom-tabs [data-tab="${tab}"]`).click();

async function edit(page: Page, field: string, text: string) {
  const input = page.locator(`#inspector [data-field="${field}"]`);
  await input.fill(text);
  await input.press(field === "name" ? "Enter" : "Tab");
}

test("an element's history: each change with before and after; a value set back", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  await edit(page, "name", "Client");
  await expect(node(page, "Client")).toHaveCount(1);
  await edit(page, "doc", "Buys from us");
  await bottomTab(page, "history");

  await expect(history(page).locator(".insp-title")).toHaveText("History of Client");
  await expect(history(page).locator(".hist-entry")).toHaveCount(2);
  await expect(history(page).locator(".hist-entry").first()).toContainText("Documentation");
  await expect(history(page).locator(".hist-entry").first()).toContainText("version 2");
  // The sample's Customer has a documentation already (it shows struck through).
  await expect(rows(page)).toHaveText([/^DocumentationLine one\s+Line two .* → Buys from usRestore$/, /^NameCustomer → ClientRestore$/]);
  await page.screenshot({ path: `${SCREENS}/h1-history-of-an-element.png` });

  await rows(page).filter({ hasText: "Customer → Client" }).getByRole("button", { name: "Restore" }).click();
  await expect(node(page, "Customer")).toHaveCount(1);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Rename (Ctrl+Z)");
  await expect(history(page).locator(".hist-entry")).toHaveCount(3);
  await expect(rows(page).first()).toHaveText(/^NameClient → Customer/);
  await expect(rows(page).filter({ hasText: "Customer → Client" }).getByRole("button", { name: "Restore" })).toHaveCount(0);
});

test("a view's history lists its figures, a deleted one too, and shows the view as it was", async ({ page }) => {
  await loadSample(page);
  await node(page, "Order").click();
  await page.keyboard.press("Delete");
  await expect(node(page, "Order")).toHaveCount(0);
  await treeItem(page, "Main View").click();
  await bottomTab(page, "history");
  await expect(history(page).locator(".insp-title")).toHaveText("History of Main View");
  await expect(rows(page).filter({ hasText: "Order · Deleted" })).toHaveCount(1);

  // Version 0 is not in the list; the change before the delete is: the view as opened.
  await page.keyboard.press("Control+z");
  await bottomTab(page, "inspector");
  await node(page, "Customer").click();
  await edit(page, "name", "Client");
  await node(page, "Order").click();
  await page.keyboard.press("Delete");
  await treeItem(page, "Main View").click();
  await bottomTab(page, "history");
  const entries = history(page).locator(".hist-entry");
  await expect(entries.first()).toContainText("Delete from View");
  await entries.nth(1).getByRole("button", { name: "Show View as It Was" }).click();
  const then = page.locator("dialog.view-then-dialog");
  await expect(then.locator("h3")).toHaveText(/^Main View after version \d+$/);
  await expect(then.locator('svg g.node[data-name="Order"]')).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/h2-view-as-it-was.png` });
  await then.getByRole("button", { name: "Close" }).click();
  await expect(node(page, "Order")).toHaveCount(0);
});

test("the history survives a reload and is saved as JSON next to the model", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  await edit(page, "name", "Client");
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "1", { timeout: 5000 });
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
  await node(page, "Client").click();
  await bottomTab(page, "history");
  await expect(rows(page)).toHaveText([/^NameCustomer → Client/]);

  const [download] = await Promise.all([page.waitForEvent("download"), history(page).getByRole("button", { name: "Save History…" }).click()]);
  expect(download.suggestedFilename()).toBe("basic.history.json");
  const file = JSON.parse(await readFile(await download.path(), "utf8")) as { beamFormat: number; kind: string; transactions: { label: string }[] };
  expect([file.beamFormat, file.kind]).toEqual([1, "beam-transaction-log"]);
  expect(file.transactions.map((t) => t.label)).toEqual(["Rename"]);
});
