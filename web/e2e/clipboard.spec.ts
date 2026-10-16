// Copy, cut and paste (Archi's CopySnapshot rules; core tests in crates/archimate-core/tests/clipboard.rs).
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`svg g.node[data-name="${name}"]`);

test("copy to another view references the elements; pasting again makes copies", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  await node(page, "Buyer").click({ modifiers: ["Shift"] });
  await page.keyboard.press("Control+c");
  await expect(page.locator("#hint")).toContainText("Copied 2 objects");

  await page.locator("#tree .item.view", { hasText: "Second View" }).click();
  await page.locator("#canvas").click({ position: { x: 5, y: 5 } });
  await page.keyboard.press("Control+v");
  await expect(node(page, "Customer")).toHaveCount(1);
  await expect(node(page, "Buyer")).toHaveCount(1);
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Paste (Ctrl+Z)");

  // The view now shows them: the next paste creates copies, 10/10 further.
  await page.keyboard.press("Control+v");
  await expect(node(page, "Customer (copy)")).toHaveCount(1);
  await expect(page.locator("#status")).toContainText("15 elements, 10 relationships");
  await page.screenshot({ path: `${SCREENS}/60-paste-copies.png` });
  await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
});

test("cut removes from the view only; paste here puts it back at the mouse", async ({ page }) => {
  await loadSample(page);
  await node(page, "Order").click();
  await page.keyboard.press("Control+x");
  await expect(node(page, "Order")).toHaveCount(0);
  await expect(page.locator("#status")).toContainText("13 elements");

  const svg = (await page.locator("#canvas svg").boundingBox())!;
  await page.mouse.click(svg.x + 880, svg.y + 160, { button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Paste Here/ })
    .click();
  await expect(node(page, "Order")).toHaveCount(1);
  const [x, y] = (await node(page, "Order").getAttribute("data-bounds"))!.split(" ").map(Number);
  expect([x, y]).toEqual([880, 160]);
  await expect(page.locator("#status")).toContainText("13 elements");
});
