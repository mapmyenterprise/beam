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

test("the History tab is sized like the other bottom tabs: it resizes and its changes scroll", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  for (let i = 1; i <= 12; i++) await edit(page, "name", `Customer ${i}`);
  await expect(node(page, "Customer 12")).toHaveCount(1);
  const inspector0 = (await page.locator("#inspector").boundingBox())!.height;
  await bottomTab(page, "history");
  await expect(history(page).locator(".hist-entry")).toHaveCount(12);
  const height = async () => Math.round((await history(page).boundingBox())!.height);
  expect(await height()).toBe(Math.round(inspector0));
  expect(await history(page).evaluate((e) => e.scrollHeight > e.clientHeight)).toBe(true);

  // The splitter starts from the shown tab, not from the hidden Properties.
  const bar = (await page.locator("#inspector-resize").boundingBox())!;
  await page.mouse.move(bar.x + bar.width / 2, bar.y + bar.height / 2);
  await page.mouse.down();
  await page.mouse.move(bar.x + bar.width / 2, bar.y + bar.height / 2 - 80, { steps: 5 });
  await page.mouse.up();
  expect(await height()).toBe(Math.round(inspector0 + 80));

  // Scrolled down, the head and the filter stay at the top.
  await history(page).evaluate((e) => (e.scrollTop = e.scrollHeight));
  const top = (await history(page).locator(".hist-top").boundingBox())!;
  expect(Math.round(top.y)).toBe(Math.round((await history(page).boundingBox())!.y));
  await page.screenshot({ path: `${SCREENS}/h3-history-scrolled.png` });
});

test("the history is filtered by kind of change, undo steps and text", async ({ page }) => {
  await loadSample(page);
  await node(page, "Order").click();
  await page.keyboard.press("Delete");
  await page.keyboard.press("Control+z");
  await expect(node(page, "Order")).toHaveCount(1);
  const b = (await node(page, "Customer").locator("rect").first().boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2 + 60, b.y + b.height / 2 + 30, { steps: 6 });
  await page.mouse.up();
  await treeItem(page, "Main View").click();
  await bottomTab(page, "history");

  const entries = history(page).locator(".hist-entry:visible");
  const chip = (group: string) => history(page).locator(`.hist-filter button[data-group="${group}"]`);
  await expect(entries).toHaveCount(3);
  await expect(history(page).locator(".hist-count")).toHaveText("3 changes");
  await expect(chip("structure")).toContainText("2");
  await expect(chip("layout")).toContainText("1");

  await chip("structure").click();
  await expect(chip("structure")).toHaveAttribute("aria-pressed", "false");
  await expect(entries).toHaveCount(1);
  await expect(rows(page).filter({ visible: true })).toHaveText([/^Customer · Position and size/]);
  await expect(history(page).locator(".hist-count")).toHaveText("1 of 3 changes");
  await page.screenshot({ path: `${SCREENS}/h4-history-filtered.png` });

  await chip("structure").click();
  await chip("undo").click();
  await expect(entries).toHaveCount(2);
  await chip("undo").click();

  await history(page).locator('[data-action="history-search"]').fill("order");
  await expect(entries).toHaveCount(2);
  await history(page).locator('[data-action="history-search"]').fill("no such value");
  await expect(entries).toHaveCount(0);
  await expect(history(page).getByText("No change matches the filter.")).toBeVisible();
  await history(page).locator('[data-action="history-search"]').fill("");
  await expect(entries).toHaveCount(3);
});
