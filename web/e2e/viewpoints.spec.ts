// Viewpoints in the UI: the view's Viewpoint select in the inspector, ghosted figures and
// connections on the canvas, the palette restricted to allowed types and the model tree greying
// disallowed concepts, as Archi does. The core is oracle-tested in
// crates/archimate-core/tests/viewpoints_oracle.rs; compare the screenshot with Archi's render
// tests/fixtures/expected/viewpoint-main-view.png.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
const ghostNames = (page: Page) => page.locator("#canvas g.node.ghost").evaluateAll((gs) => gs.map((g) => g.getAttribute("data-name")).sort());
const paletteItem = (page: Page, kind: string) => page.locator(`#palette .palette-item[data-kind="${kind}"]`);
const paletteGroup = (page: Page, name: string) =>
  page.locator("#palette .palette-group", { has: page.locator("summary", { hasText: new RegExp(`^${name}$`) }) });

test("viewpoint select ghosts figures, filters the palette and greys the tree; undo restores", async ({ page }) => {
  await loadSample(page);
  await treeItem(page, "Main View").click();
  const select = page.locator('#inspector select[data-field="viewpoint"]');
  await expect(select.locator("option")).toHaveCount(26);
  await expect(select.locator("option").first()).toHaveText("None");
  await expect(select).toHaveValue("");
  await expect(page.locator("#canvas g.node.ghost")).toHaveCount(0);

  await select.selectOption({ label: "Application Cooperation" });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Viewpoint (Ctrl+Z)");
  await expect(select).toHaveValue("application_cooperation");

  // Canvas: the same figures and connections as in Archi's render.
  expect(await ghostNames(page)).toEqual(["App Server", "Buyer", "Customer", "Order", "Place Order", "Runtime"]);
  await expect(page.locator("#canvas g.conn.ghost")).toHaveCount(5);
  await expect(page.locator("#canvas g.conn:not(.ghost)")).toHaveCount(1);
  const customer = page.locator('#canvas g.node.ghost[data-name="Customer"]');
  await expect(customer.locator('[fill="#ffffb5"]').first()).toHaveAttribute("fill-opacity", "0.39");
  await expect(customer.locator("text")).toHaveAttribute("fill", "#a0a0a0");
  // A ghosted parent does not ghost its allowed child, notes and groups are never ghosted.
  await expect(page.locator('#canvas g.node[data-name="Shop App"]')).not.toHaveClass(/ghost/);

  // Palette: only allowed types; empty groups disappear; Note and Group stay.
  await expect(paletteItem(page, "BusinessActor")).toBeHidden();
  await expect(paletteGroup(page, "Business")).toBeHidden();
  await expect(paletteItem(page, "ApplicationComponent")).toBeVisible();
  await expect(paletteItem(page, "Location")).toBeVisible();
  await expect(paletteItem(page, "Note")).toBeVisible();

  // Tree: disallowed elements and relationships touching them are grey.
  await expect(treeItem(page, "Customer")).toHaveClass(/vp-greyed/);
  await expect(treeItem(page, "Shop App")).not.toHaveClass(/vp-greyed/);
  await page.locator("#canvas svg").screenshot({ path: `${SCREENS}/61-viewpoint-ghosted.png` });
  await page.screenshot({ path: `${SCREENS}/62-viewpoint-workbench.png` });

  // The other view has no viewpoint: switching to it lifts the restrictions.
  await treeItem(page, "Second View").click();
  await expect(paletteItem(page, "BusinessActor")).toBeVisible();
  await expect(treeItem(page, "Customer")).not.toHaveClass(/vp-greyed/);
  await treeItem(page, "Main View").click();
  await expect(treeItem(page, "Customer")).toHaveClass(/vp-greyed/);

  await page.click("#undo");
  await expect(page.locator("#canvas g.node.ghost")).toHaveCount(0);
  await expect(paletteItem(page, "BusinessActor")).toBeVisible();
  await expect(treeItem(page, "Customer")).not.toHaveClass(/vp-greyed/);
  await expect(page.locator('#inspector select[data-field="viewpoint"]')).toHaveValue("");
});

test("an armed palette type that the new viewpoint forbids is disarmed", async ({ page }) => {
  await loadSample(page);
  await paletteItem(page, "BusinessActor").click();
  await expect(paletteItem(page, "BusinessActor")).toHaveClass(/active/);
  await treeItem(page, "Main View").click();
  await page.locator('#inspector select[data-field="viewpoint"]').selectOption("application_cooperation");
  await expect(paletteItem(page, "BusinessActor")).toBeHidden();
  await expect(page.locator("#palette .palette-item.active")).toHaveCount(0);
});
