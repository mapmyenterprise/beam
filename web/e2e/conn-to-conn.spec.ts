// Relationships to relationships on the canvas (backlog 38): the Connect tool takes a connection as
// target, and a connection's target end can be dragged onto another connection. The model side is
// checked against Archi's own file in crates/archimate-core/tests/conn_to_conn_edit.rs.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

async function centre(page: Page, name: string) {
  const [x, y, w, h] = (await page.locator(`svg g.node[data-name="${name}"]`).getAttribute("data-bounds"))!.split(" ").map(Number);
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  return { x: svg.x + x + w / 2, y: svg.y + y + h / 2 };
}

const half = (p: { x: number; y: number }, q: { x: number; y: number }) => ({ x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 });

test("associate an element with a relationship, then move the end to another relationship", async ({ page }) => {
  await loadSample(page);
  const [customer, buyer, placeOrder, order] = [await centre(page, "Customer"), await centre(page, "Buyer"), await centre(page, "Place Order"), await centre(page, "Order")];
  // The assignment Customer → Buyer runs horizontally between the two figures.
  const assignment = half(customer, buyer);

  await page.click("#tool-connect");
  await page.mouse.click(order.x, order.y);
  await page.mouse.click(assignment.x, assignment.y);
  const menu = page.locator(".menu");
  await expect(menu).toContainText("Order →");
  await menu.getByRole("menuitem", { name: "Association" }).click();
  await expect(page.locator("#status")).toContainText("10 relationships");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Association (Ctrl+Z)");
  await page.screenshot({ path: `${SCREENS}/73-association-to-relationship.png` });

  // The new connection is selected; its target end sits on the assignment's midpoint. Connect stays
  // active after a connection: switch back to Select (keeps the selection).
  await page.click("#tool-select");
  const end = (await page.locator(`svg .conn-end[data-end="target"]`).boundingBox())!;
  expect(Math.abs(end.x + end.width / 2 - assignment.x)).toBeLessThan(4);
  expect(Math.abs(end.y + end.height / 2 - assignment.y)).toBeLessThan(4);

  // Drag that end onto the "performs" connection (Buyer → Place Order).
  const performs = half(buyer, placeOrder);
  await page.mouse.move(end.x + end.width / 2, end.y + end.height / 2);
  await page.mouse.down();
  await page.mouse.move(performs.x, performs.y, { steps: 8 });
  await page.mouse.up();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Change Target Connection (Ctrl+Z)");
  await expect(page.locator("#inspector .insp-ends")).toContainText("Order → performs");
  await page.screenshot({ path: `${SCREENS}/74-association-reconnected.png` });

  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("9 relationships");
});
