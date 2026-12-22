// UI tests for the creation tools on the canvas: when Archi gives the Select tool back (story 82)
// and the Magic Connector (story 90a). The model logic is oracle-tested in Rust.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("beam.canvas", JSON.stringify({ snapToGrid: false, guides: false, spacing: false })));
});

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

function node(page: Page, name: string) {
  return page.locator(`svg g.node[data-name="${name}"]`);
}

/** Click at a position given in view (SVG) coordinates. */
async function clickView(page: Page, x: number, y: number, modifiers: ("Shift" | "Control")[] = []) {
  const svg = await page.locator("#canvas svg").boundingBox();
  await page.mouse.click(svg!.x + x, svg!.y + y, { modifiers } as never);
}

async function elements(page: Page): Promise<number> {
  const m = ((await page.locator("#status").textContent()) ?? "").match(/(\d+) elements/);
  return Number(m?.[1]);
}

test("after a connection the Select tool is back and the new connection is selected (Archi)", async ({ page }) => {
  await loadSample(page);
  await page.click("#tool-connect");
  await expect(page.locator("#tool-connect")).toHaveClass(/active/);
  await node(page, "Customer").click();
  await node(page, "Buyer").click();
  await page.locator(".menu").getByRole("menuitem", { name: "Assignment" }).click();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Assignment (Ctrl+Z)");
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
  await expect(page.locator("#tool-connect")).not.toHaveClass(/active/);
  // Selected: its two end handles are shown, and the inspector shows the relationship.
  await expect(page.locator("svg .conn-end")).toHaveCount(2);
  await expect(page.locator("#inspector")).toContainText("Assignment");

  // Dismissing the menu ends the gesture too.
  await page.click("#tool-connect");
  await node(page, "Customer").click();
  await node(page, "Buyer").click();
  await expect(page.locator(".menu")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".menu")).toHaveCount(0);
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
});

test("a double-click or Shift+click keeps the Connect tool until Esc", async ({ page }) => {
  await loadSample(page);
  await page.dblclick("#tool-connect");
  await expect(page.locator("#tool-connect")).toHaveClass(/sticky/);
  await node(page, "Customer").click();
  await node(page, "Buyer").click();
  await page.locator(".menu").getByRole("menuitem", { name: "Assignment" }).click();
  await expect(page.locator("#tool-connect")).toHaveClass(/active/);
  await expect(page.locator("#hint")).toHaveText("Click the source element (Esc to stop connecting)");
  // A second connection straight away.
  await node(page, "Buyer").click();
  await node(page, "Place Order").click();
  await page.locator(".menu").getByRole("menuitem", { name: "Association" }).click();
  await expect(page.locator("#status")).toContainText("11 relationships");
  await expect(page.locator("#tool-connect")).toHaveClass(/sticky/);
  await page.screenshot({ path: `${SCREENS}/82-connect-sticky.png` });
  await page.keyboard.press("Escape");
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
  await expect(page.locator("#tool-connect")).not.toHaveClass(/sticky/);

  // Shift+click works the same; a plain click clears it again.
  await page.click("#tool-connect", { modifiers: ["Shift"] });
  await expect(page.locator("#tool-connect")).toHaveClass(/sticky/);
  await page.click("#tool-connect");
  await expect(page.locator("#tool-connect")).not.toHaveClass(/sticky/);
});

test("element tools: one element, then Select; Shift+click or double-click keeps them", async ({ page }) => {
  await loadSample(page);
  const before = await elements(page);
  const role = page.locator(`#palette .palette-item[data-kind="BusinessRole"]`);
  await role.click();
  await clickView(page, 900, 80);
  await expect(page.locator("#status")).toContainText(`${before + 1} elements`);
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
  await expect(role).not.toHaveClass(/active/);

  await role.click({ modifiers: ["Shift"] });
  await expect(role).toHaveClass(/sticky/);
  await clickView(page, 900, 200);
  await clickView(page, 900, 320);
  await expect(page.locator("#status")).toContainText(`${before + 3} elements`);
  await expect(role).toHaveClass(/active/);
  await expect(page.locator("#hint")).toContainText("stays active");
  await page.keyboard.press("Escape");
  await expect(role).not.toHaveClass(/active/);

  const goal = page.locator(`#palette .palette-item[data-kind="Goal"]`);
  await goal.dblclick();
  await expect(goal).toHaveClass(/sticky/);
  await clickView(page, 900, 440);
  await clickView(page, 900, 560);
  await expect(page.locator("#status")).toContainText(`${before + 5} elements`);
  // Another tool ends it.
  await page.click("#tool-select");
  await expect(goal).not.toHaveClass(/active/);
});
