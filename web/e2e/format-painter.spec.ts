// UI test for Archi's Format Painter (story 90b). What is copied is oracle-tested in Rust
// (crates/archimate-core/tests/format_painter_oracle.rs); this checks that the tool drives it.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

function node(page: Page, name: string) {
  return page.locator(`svg g.node[data-name="${name}"]`);
}

const fill = (page: Page, name: string) => node(page, name).locator("rect").first().getAttribute("fill");

test("pick up a figure's format, paste it onto others, one undo step each; double-click clears", async ({ page }) => {
  await loadSample(page);
  const button = page.locator("#tool-format");
  await button.click();
  await expect(page.locator("#hint")).toHaveText("Click a figure or connection to copy its format");

  // Junctions are not painted (Archi's isPaintableObject).
  await page.locator('svg g.node[data-name=""]').first().click();
  await expect(page.locator("#hint")).toHaveText("Archi does not copy the format of junctions and images");

  // Place Order has a yellow fill of its own.
  await node(page, "Place Order").click();
  await expect(button).toHaveClass(/primed/);
  const before = await fill(page, "Order");
  await node(page, "Order").click();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Format Painter (Ctrl+Z)");
  expect(await fill(page, "Order")).toBe(await fill(page, "Place Order"));
  await node(page, "Buyer").click();
  expect(await fill(page, "Buyer")).toBe(await fill(page, "Place Order"));
  // The tool stays active, as in Archi.
  await expect(button).toHaveClass(/active/);
  await page.screenshot({ path: `${SCREENS}/90b-format-painter.png` });

  await page.keyboard.press("Control+z");
  expect(await fill(page, "Order")).toBe(await fill(page, "Place Order"));
  expect(await fill(page, "Buyer")).not.toBe(await fill(page, "Place Order"));
  await page.keyboard.press("Control+z");
  expect(await fill(page, "Order")).toBe(before);

  // A double-click on empty canvas empties it; the next click picks up again.
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  await page.mouse.click(svg.x + 860, svg.y + 640);
  await page.mouse.click(svg.x + 860, svg.y + 640);
  await expect(button).not.toHaveClass(/primed/);
  await expect(page.locator("#hint")).toHaveText("Click a figure or connection to copy its format");

  // The saved file holds Archi's attributes: paint Order like Place Order again and save.
  await node(page, "Place Order").click();
  await node(page, "Order").click();
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const xml = await (await import("node:fs/promises")).readFile(await download.path(), "utf8");
  expect(xml.match(/fillColor="#ffcc00"/g)).toHaveLength(2);
  await page.keyboard.press("Escape");
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
  // Picked-up format survives leaving the tool (Archi's FormatPainterInfo is global).
  await expect(button).toHaveClass(/primed/);
  // A double-click on the button clears it.
  await button.dblclick();
  await expect(button).not.toHaveClass(/primed/);
});
