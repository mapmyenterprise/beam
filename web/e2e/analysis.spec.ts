// Analysis tab: Archi's Navigator (Down/Up, pin) and the depth analysis (N1…Nk, direction,
// filters, select on view). Traversal rules: crates/archimate-core/tests/analysis.rs.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
const analysis = (page: Page) => page.locator("#analysis");

test("navigator down and up like Archi; clicking a node keeps the root; pin", async ({ page }) => {
  await loadSample(page);
  await treeItem(page, "Buyer").click();
  await page.locator('#bottom-tabs [data-tab="analysis"]').click();
  await expect(analysis(page).locator(".an-head")).toContainText("Buyer");

  // Down: Buyer -> Assignment "performs" -> … Place Order.
  const root = analysis(page).locator(".an-tree > li");
  await expect(root.locator("> ul > li")).toHaveCount(1);
  await expect(root.locator("> ul > li").first()).toContainText('Assignment "performs"');
  await root.locator("> ul > li").first().locator("> .an-toggle").click();
  await expect(root.locator("> ul > li > ul > li").last()).toContainText("Place Order");
  await page.screenshot({ path: `${SCREENS}/68-analysis.png` });

  // Up: Buyer <- Assignment <- Customer.
  await analysis(page).getByRole("radio", { name: "Up", exact: true }).check();
  await root.locator("> ul > li").first().locator("> .an-toggle").click();
  await expect(root.locator("> ul > li > ul > li").last()).toContainText("Customer");

  // A click inside the navigator inspects the concept but keeps the root.
  await root.locator("> ul > li > ul > li").last().locator("> .an-node").click();
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Customer");
  await expect(analysis(page).locator(".an-head")).toContainText("Buyer");

  // Pin: selecting another concept elsewhere does not change the analysis.
  await analysis(page).getByRole("checkbox", { name: "Pin", exact: true }).check();
  await treeItem(page, "Order").click();
  await page.locator('#bottom-tabs [data-tab="analysis"]').click();
  await expect(analysis(page).locator(".an-head")).toContainText("Buyer");
  await analysis(page).getByRole("checkbox", { name: "Pin", exact: true }).uncheck();
  await expect(analysis(page).locator(".an-head")).toContainText("Order");
});

test("depth analysis: levels, direction, filters, select on view", async ({ page }) => {
  await loadSample(page);
  // From the canvas context menu.
  await page.locator('#canvas g.node[data-name="Buyer"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Analyse Relations" }).click();
  await expect(page.locator('#bottom-tabs [data-tab="analysis"]')).toHaveAttribute("aria-selected", "true");
  const level = (d: number) => analysis(page).locator(`.an-list li[data-depth="${d}"]`);
  // Both directions, N2 by default.
  await expect(level(1)).toHaveCount(2); // Customer, Place Order
  await expect(level(2).first()).toBeVisible();

  await analysis(page).locator('select[data-field="direction"]').selectOption("out");
  await expect(level(1)).toHaveCount(1);
  await expect(level(1).first()).toContainText("Place Order");

  await analysis(page).locator('select[data-field="direction"]').selectOption("both");
  await analysis(page).locator('details[data-field="exclude"] summary').click();
  await analysis(page).locator('details[data-field="exclude"]').getByLabel("Business Process").check();
  await expect(level(1)).toHaveCount(1);
  await expect(level(1).first()).toContainText("Customer");

  await analysis(page).getByRole("button", { name: "Select on View" }).click();
  // Buyer and Customer figures plus the assignment between them.
  await expect(page.locator("#canvas .selection")).toHaveCount(2);
});
