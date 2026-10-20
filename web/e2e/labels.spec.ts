// Label expressions in the UI: Archi's Label tab for figures, connections and folders. The
// rendering rules are tested in crates/archimate-core/tests/labels.rs (and the Archi oracle).
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const figureText = (page: Page, name: string) => page.locator(`#canvas g.node[data-name="${name}"] text`).allTextContents();

test("a figure's label expression, undo", async ({ page }) => {
  await loadSample(page);
  await page.locator('#canvas g.node[data-name="Shop App"]').click({ position: { x: 20, y: 50 } });
  const area = page.locator('#inspector [data-field="labelExpression"]');
  await area.fill("${name} (${property:owner})\\n${type}");
  await area.press("Control+Enter");
  // Two lines from the expression (the second wraps in the 160 px figure).
  await expect.poll(async () => (await figureText(page, "Shop App")).join(" ")).toBe("Shop App (Team A) Application Component");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Label Expression (Ctrl+Z)");
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/71-label-expression.png` });
  await page.keyboard.press("Control+z");
  await expect.poll(() => figureText(page, "Shop App")).toEqual(["Shop App"]);
});

test("hide a connection's name", async ({ page }) => {
  await loadSample(page);
  const label = page.locator("#canvas g.conn text", { hasText: "performs" });
  await expect(label).toHaveCount(1);
  // Select the "performs" connection through its label's line.
  const box = (await label.boundingBox())!;
  await page.mouse.click(box.x - 6, box.y + box.height / 2);
  await page.locator('#inspector [data-field="nameVisible"]').uncheck();
  await expect(label).toHaveCount(0);
  await page.locator('#inspector [data-field="nameVisible"]').check();
  await expect(label).toHaveCount(1);
});

test("a folder's label expression labels the items in the model tree", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree summary", { hasText: /^Business \(\d+\)$/ }).click();
  const area = page.locator('#inspector [data-field="labelExpression"]');
  await area.fill("${type}: ${name}");
  await area.press("Control+Enter");
  await expect(page.locator("#tree .item", { hasText: "Business Actor: Customer" })).toHaveCount(1);
  await expect(page.locator("#tree .item", { hasText: /^Business Role: Buyer$/ })).toHaveCount(1);
});
