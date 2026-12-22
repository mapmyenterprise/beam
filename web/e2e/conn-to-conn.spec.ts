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

test("associate an element with a relationship, move the end to another one, start one on a relationship", async ({ page }) => {
  await loadSample(page);
  const [customer, buyer, placeOrder, order] = [
    await centre(page, "Customer"),
    await centre(page, "Buyer"),
    await centre(page, "Place Order"),
    await centre(page, "Order"),
  ];
  // The assignment Customer → Buyer runs horizontally between the two figures.
  const assignment = half(customer, buyer);

  await page.click("#tool-connect");
  await page.mouse.click(order.x, order.y);
  await page.mouse.click(assignment.x, assignment.y);
  const menu = page.locator(".menu");
  await expect(menu).toContainText("Order →");
  await menu.getByRole("menuitem", { name: "Associated to" }).click();
  await expect(page.locator("#status")).toContainText("10 relationships");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Association (Ctrl+Z)");
  await page.screenshot({ path: `${SCREENS}/73-association-to-relationship.png` });

  // The new connection is selected; its target end sits on the assignment's midpoint. The Select
  // tool is back after a connection, as in Archi (story 82).
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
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

  // An association that starts on a relationship: from "performs" (left of its midpoint, where
  // the moved association now ends) to Order Service.
  const service = await centre(page, "Order Service");
  await page.click("#tool-connect");
  await page.mouse.click(buyer.x + (performs.x - buyer.x) * 0.75, performs.y);
  await expect(page.locator("svg polyline.connect-outline")).toHaveCount(1);
  await page.mouse.click(service.x, service.y);
  await expect(menu).toContainText("performs → Order Service");
  // Only an association, both ways (Archi's Magic Connector offers the reverse direction too).
  await expect(menu.getByRole("menuitem")).toHaveCount(2);
  await menu.getByRole("menuitem", { name: "Associated to" }).click();
  await expect(page.locator("#status")).toContainText("11 relationships");
  await page.click("#tool-select");
  await expect(page.locator("#inspector .insp-ends")).toContainText("performs → Order Service");
  await page.screenshot({ path: `${SCREENS}/75-association-from-relationship.png` });

  for (let i = 0; i < 3; i++) await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("9 relationships");
});
