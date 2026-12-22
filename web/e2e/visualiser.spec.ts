// Visualiser tab (backlog 42): the graph around the selection with any depth, filters, presets,
// drill down, hide and pin, Generate View. The graph and the layouts are tested in Rust
// (crates/archimate-core/tests/visualiser.rs); these check that the UI drives them.
import fs from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const vis = (page: Page) => page.locator("#visualiser");
const nodes = (page: Page) => vis(page).locator("svg g.node");
const node = (page: Page, name: string) => vis(page).locator(`svg g.node[data-name="${name}"]`);

async function visualise(page: Page, name: string) {
  await page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) }).click();
  await page.click("#pane-visualiser");
  await expect(vis(page)).toBeVisible();
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    if (!sessionStorage.getItem("cleared")) {
      localStorage.removeItem("beam.visualiser");
      localStorage.removeItem("beam.visualiserPresets");
      sessionStorage.setItem("cleared", "1");
    }
  });
});

test("follows the selection, with any depth, direction and layout", async ({ page }) => {
  await loadSample(page);
  await visualise(page, "Buyer");
  await expect(page.locator("#canvas")).toBeHidden();
  await expect(page.locator("#view-toolbar")).toHaveClass(/inactive/);
  // Archi's default: depth 1.
  await expect(nodes(page)).toHaveCount(3);
  await expect(vis(page).locator(".vis-status")).toHaveText("Buyer · Elements: 3 · Relationships: 2");
  await expect(vis(page).locator("svg .vis-centre")).toHaveCount(1);
  await vis(page).locator("input[name=depth]").fill("3");
  await vis(page).locator("input[name=depth]").press("Enter");
  await expect(nodes(page)).toHaveCount(8);
  await vis(page).locator("input[name=depth]").fill("2");
  await vis(page).locator("input[name=depth]").press("Enter");
  await expect(nodes(page)).toHaveCount(6);
  await vis(page).getByLabel("All", { exact: true }).check();
  await expect(nodes(page)).toHaveCount(8);
  await expect(vis(page).locator("input[name=depth]")).toBeDisabled();
  await vis(page).locator("select[name=direction]").selectOption("out");
  await expect(nodes(page)).toHaveCount(4);
  await vis(page).locator("select[name=direction]").selectOption("both");
  await vis(page).locator("select[name=layout]").selectOption("radial");
  await expect(nodes(page)).toHaveCount(8);
  await page.screenshot({ path: `${SCREENS}/78-visualiser.png` });

  // Selecting another element elsewhere re-centres (unless pinned); the settings are kept.
  await page.locator("#tree .item", { hasText: /^Sales$/ }).click();
  await expect(vis(page).locator(".vis-status")).toHaveText("Sales · Elements: 2 · Relationships: 1");
  await vis(page).getByLabel("Pin", { exact: true }).check();
  await page.locator("#tree .item", { hasText: /^Customer$/ }).click();
  await expect(vis(page).locator(".vis-status")).toHaveText("Sales · Elements: 2 · Relationships: 1");

  // Clicking a node shows its properties but keeps the centre.
  await node(page, "Grow Revenue").click();
  await expect(page.locator("#inspector")).toContainText("Grow Revenue");
  await expect(vis(page).locator(".vis-status")).toHaveText("Sales · Elements: 2 · Relationships: 1");

  // Back to the view.
  await page.locator(".tab[data-kind=view]", { hasText: "Main View" }).click();
  await expect(page.locator("#canvas svg")).toBeVisible();
  await expect(page.locator(".tab.active")).toHaveText(/Main View/);
});

test("filters, and presets kept in Settings", async ({ page }) => {
  await loadSample(page);
  await visualise(page, "Buyer");
  await vis(page).getByLabel("All", { exact: true }).check();
  await expect(nodes(page)).toHaveCount(8);
  await vis(page).locator("input[name=text]").fill("order");
  // Elements without "order" are hidden but walked through (Archi), the centre always shows.
  await expect(nodes(page)).toHaveCount(5);
  await expect(vis(page).getByRole("button", { name: "Filter (1)" })).toBeVisible();

  // Only the Business layer.
  await vis(page).locator("input[name=text]").fill("");
  await expect(nodes(page)).toHaveCount(8);
  const elements = vis(page).locator('.vis-types[data-field="element"]');
  await elements.getByRole("button", { name: "None" }).click();
  await expect(nodes(page)).toHaveCount(1);
  await vis(page).locator('.vis-types[data-field="element"] summary', { hasText: "Business" }).locator("input").check();
  await expect(nodes(page)).toHaveCount(4); // Buyer, Place Order, Customer, Order
  await page.screenshot({ path: `${SCREENS}/79-visualiser-filter.png` });

  await vis(page).getByRole("button", { name: "Save as Preset…" }).click();
  await page.locator("dialog input[name=preset-name]").fill("Business only");
  await page.locator("dialog").getByRole("button", { name: "Save" }).click();
  await vis(page).getByRole("button", { name: "Reset Filters" }).click();
  await expect(nodes(page)).toHaveCount(8);
  await vis(page).locator("select[name=preset]").selectOption({ label: "Business only" });
  await expect(nodes(page)).toHaveCount(4);

  // Settings ▸ Visualiser: the preset, shared as a file with a format version.
  await page.click("#settings");
  const settings = page.locator("dialog.settings-dialog");
  await settings.locator("nav").getByRole("button", { name: "Visualiser" }).click();
  await expect(settings.locator("input[name=preset-0]")).toHaveValue("Business only");
  const [d] = await Promise.all([page.waitForEvent("download"), settings.getByRole("button", { name: "Save to File…" }).click()]);
  expect(d.suggestedFilename()).toBe("beam-visualiser-presets.json");
  const file = JSON.parse(await fs.readFile(await d.path(), "utf8"));
  expect(file.beamFormat).toBe(1);
  expect(file.kind).toBe("beam-visualiser-presets");
  expect(file.presets[0].name).toBe("Business only");
  expect(file.presets[0].settings.elementKinds).toContain("BusinessRole");
});

test("drill down and back, hide and pin nodes", async ({ page }) => {
  await loadSample(page);
  await visualise(page, "Buyer");
  await expect(vis(page).locator('[data-action="back"]')).toBeDisabled();
  await node(page, "Place Order").dblclick();
  await expect(vis(page).locator(".vis-status")).toHaveText("Place Order · Elements: 5 · Relationships: 4");
  await expect(vis(page).locator('[data-action="back"]')).toBeEnabled();
  await vis(page).locator('[data-action="back"]').click();
  await expect(vis(page).locator(".vis-status")).toHaveText("Buyer · Elements: 3 · Relationships: 2");
  await node(page, "Place Order").dblclick();
  await vis(page).locator('[data-action="home"]').click();
  await expect(vis(page).locator(".vis-status")).toHaveText("Buyer · Elements: 3 · Relationships: 2");

  // Hide from the context menu: not shown, not walked through.
  await node(page, "Customer").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Hide" }).click();
  await expect(node(page, "Customer")).toHaveCount(0);
  await vis(page).getByRole("button", { name: "Show 1 hidden" }).click();
  await expect(node(page, "Customer")).toHaveCount(1);

  // Drag a node: it stays there (pinned, on the grid).
  const before = await node(page, "Customer")
    .locator("rect")
    .first()
    .evaluate((r) => [Number(r.getAttribute("x")), Number(r.getAttribute("y"))]);
  const b = (await node(page, "Customer").boundingBox())!;
  await page.mouse.move(b.x + 20, b.y + 20);
  await page.mouse.down();
  await page.mouse.move(b.x + 140, b.y + 200, { steps: 6 });
  await page.mouse.up();
  await expect(vis(page).locator("svg .vis-pin")).toHaveCount(1);
  const after = await node(page, "Customer")
    .locator("rect")
    .first()
    .evaluate((r) => [Number(r.getAttribute("x")), Number(r.getAttribute("y"))]);
  // Moved by the drag, snapped to the 12 px grid (figures draw at +0.5 for sharp lines).
  expect(Math.abs(after[0] - before[0] - 120)).toBeLessThanOrEqual(6);
  expect(Math.abs(after[1] - before[1] - 180)).toBeLessThanOrEqual(6);
  expect((after[0] - before[0]) % 12).toBe(0);
  expect((after[1] - before[1]) % 12).toBe(0);
  await vis(page).getByRole("button", { name: "Unpin 1" }).click();
  await expect(vis(page).locator("svg .vis-pin")).toHaveCount(0);
});

test("whole model by layer, and Generate View as one undo step", async ({ page }) => {
  await loadSample(page);
  await page.click("#pane-visualiser");
  await vis(page).locator("select[name=mode]").selectOption("model");
  await vis(page).locator("select[name=layout]").selectOption("layers");
  await expect(nodes(page)).toHaveCount(13);
  await expect(vis(page).locator(".vis-status")).toHaveText("Whole Model · Elements: 13 · Relationships: 9");
  await page.screenshot({ path: `${SCREENS}/80-visualiser-whole-model.png` });

  // Double-click goes into a node: around it, as Archi.
  await node(page, "Buyer").dblclick();
  await expect(vis(page).locator("select[name=mode]")).toHaveValue("selection");
  await expect(vis(page).locator(".vis-status")).toHaveText("Buyer · Elements: 3 · Relationships: 2");

  await vis(page).getByRole("button", { name: "Generate View…" }).click();
  const dlg = page.locator("dialog.vis-generate-dialog");
  await expect(dlg.locator("input[name=view-name]")).toHaveValue("Generated View for Buyer");
  await dlg.getByRole("button", { name: "Generate" }).click();
  await expect(page.locator("#canvas")).toBeVisible();
  await expect(page.locator(".tab.active")).toHaveText(/Generated View for Buyer/);
  await expect(page.locator("#canvas svg g.node")).toHaveCount(3);
  await expect(page.locator("#canvas svg g.conn")).toHaveCount(2);
  await expect(page.locator("#status")).toContainText("3 views");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Generate View (Ctrl+Z)");
  await page.screenshot({ path: `${SCREENS}/81-generated-view.png` });
  await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("2 views");
  // The tab of the view that is gone closes, as Archi closes the editor of a deleted diagram.
  await expect(page.locator(".tab", { hasText: "Generated View for Buyer" })).toHaveCount(0);
});

test("Show in Visualiser from the model tree", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item", { hasText: /^Shop App$/ }).click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Show in Visualiser" }).click();
  await expect(vis(page)).toBeVisible();
  await expect(vis(page).locator(".vis-status")).toHaveText("Shop App · Elements: 2 · Relationships: 1");
});

test("a size limit: too large graphs are counted, not drawn; draw anyway, change limits, reset", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("beam.visualiserLimits", JSON.stringify({ maxNodes: 10, maxEdges: 3000 })));
  await loadSample(page);
  await page.click("#pane-visualiser");
  await vis(page).locator("select[name=mode]").selectOption("model");
  await expect(vis(page).locator(".vis-too-large")).toContainText("Too large to draw: 13 elements and 9 relationships.");
  await expect(vis(page).locator(".vis-too-large")).toContainText("The limit is 10 elements and 3,000 relationships");
  await expect(nodes(page)).toHaveCount(0);
  await page.screenshot({ path: `${SCREENS}/82-visualiser-too-large.png` });
  await vis(page).getByRole("button", { name: "Draw Anyway" }).click();
  await expect(nodes(page)).toHaveCount(13);
  // Only for that graph: another layout is checked against the limit again.
  await vis(page).locator("select[name=layout]").selectOption("radial");
  await expect(vis(page).locator(".vis-too-large")).toBeVisible();

  // The limit in Settings ▸ Visualiser.
  await vis(page).getByRole("button", { name: "Change Limits…" }).click();
  const settings = page.locator("dialog.settings-dialog");
  await expect(settings.locator("input[name=maxNodes]")).toHaveValue("10");
  await settings.locator("input[name=maxNodes]").fill("20");
  await settings.locator("input[name=maxNodes]").press("Tab");
  await settings.getByRole("button", { name: "Close" }).click();
  await vis(page).locator("select[name=layout]").selectOption("force");
  await expect(nodes(page)).toHaveCount(13);

  // Reset: around the selection, depth 1, no filters.
  await vis(page).locator("input[name=text]").fill("order");
  await expect(vis(page).getByRole("button", { name: "Filter (1)" })).toBeVisible();
  await vis(page)
    .locator(".vis-canvas")
    .click({ button: "right", position: { x: 5, y: 5 } });
  await page.locator(".menu").getByRole("menuitem", { name: "Reset Visualiser" }).click();
  await expect(vis(page).locator("select[name=mode]")).toHaveValue("selection");
  await expect(vis(page).locator("input[name=depth]")).toHaveValue("1");
  await expect(vis(page).getByRole("button", { name: "Filter", exact: true })).toBeVisible();
  // Kept after a reload: the reset settings, and the limit. Autosave (52) may open the model again.
  await page.reload();
  await expect(page.locator("#status")).toHaveText(/^(Ready\.|Restored basic\.archimate)$/);
  expect(JSON.parse((await page.evaluate(() => localStorage.getItem("beam.visualiser")))!).mode).toBe("selection");
});
