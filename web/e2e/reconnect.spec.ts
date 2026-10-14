// Reconnecting a connection end by dragging its handle (Archi: ReconnectDiagramConnectionCommand).
// The model side, including the propagation to other views, is oracle-tested in
// crates/archimate-core/tests/reconnect_oracle.rs.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

/** Centre of a figure in page coordinates. */
async function centre(page: Page, name: string) {
  const [x, y, w, h] = (await page.locator(`svg g.node[data-name="${name}"]`).getAttribute("data-bounds"))!.split(" ").map(Number);
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  return { x: svg.x + x + w / 2, y: svg.y + y + h / 2 };
}

async function selectConnectionBetween(page: Page, a: string, b: string) {
  const [p, q] = [await centre(page, a), await centre(page, b)];
  // The connection runs between the two figures: click halfway.
  await page.mouse.click((p.x + q.x) / 2, (p.y + q.y) / 2);
  await expect(page.locator("svg .conn-end")).toHaveCount(2);
}

async function dragEnd(page: Page, end: "source" | "target", onto: string) {
  const h = (await page.locator(`svg .conn-end[data-end="${end}"]`).boundingBox())!;
  const to = await centre(page, onto);
  await page.mouse.move(h.x + h.width / 2, h.y + h.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y + 10, { steps: 8 });
  await page.mouse.up();
}

test("drag a connection end onto another element: the relationship changes", async ({ page }) => {
  await loadSample(page);
  await selectConnectionBetween(page, "Customer", "Buyer");
  await expect(page.locator("#inspector .insp-ends")).toContainText("Customer → Buyer");
  await page.screenshot({ path: `${SCREENS}/50-connection-ends.png` });

  await dragEnd(page, "target", "Place Order");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Change Target Connection (Ctrl+Z)");
  await expect(page.locator("#inspector .insp-ends")).toContainText("Place Order");
  expect(await page.locator("#status").textContent()).toContain("9 relationships");
  await page.screenshot({ path: `${SCREENS}/51-reconnected.png` });

  // Not allowed: an assignment from an actor to a business object.
  await dragEnd(page, "target", "Order");
  await expect(page.locator("#hint")).toContainText("Archi doesn't allow that");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Change Target Connection (Ctrl+Z)");

  await page.keyboard.press("Control+z");
  await expect(page.locator("#inspector .insp-ends")).toContainText("Buyer");
});
