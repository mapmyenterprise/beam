// Arrange tools on the canvas: align and match size to the primary (last selected) figure,
// distribute, default size, z-order, arrow-key nudging, resize handles on all sides. The rules
// are unit-tested in crates/archimate-core/tests/layout.rs and snap.rs.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`#canvas g.node[data-name="${name}"]`).first();

async function bounds(page: Page, name: string) {
  const [x, y, width, height] = (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);
  return { x, y, width, height };
}

async function screen(page: Page, p: { x: number; y: number }) {
  const r = (await page.locator("#canvas svg").boundingBox())!;
  return { x: r.x + p.x, y: r.y + p.y };
}

/** Click a figure near its top-left corner (away from labels and lines across the middle). */
async function pick(page: Page, name: string, shift = false) {
  const b = await bounds(page, name);
  const p = await screen(page, { x: b.x + 12, y: b.y + b.height - 8 });
  if (shift) await page.keyboard.down("Shift");
  await page.mouse.click(p.x, p.y);
  if (shift) await page.keyboard.up("Shift");
  await page.waitForTimeout(450); // no double click with the next press
}

async function arrange(page: Page, item: string) {
  await page.click("#arrange-menu");
  await page.getByRole("menuitem", { name: new RegExp(`^${item}`) }).click();
}

test("align and match to the primary selection; the primary is outlined solid", async ({ page }) => {
  await loadSample(page);
  await pick(page, "Order");
  await page.click("#arrange-menu");
  await expect(page.getByRole("menuitem", { name: /^Align Left/ })).toBeDisabled();
  await page.keyboard.press("Escape"); // closes the menu and clears the selection
  await pick(page, "Order");

  await pick(page, "Customer", true); // primary = Customer
  const customerId = await node(page, "Customer").getAttribute("data-id");
  await expect(page.locator(`#canvas .selection.primary[data-id="${customerId}"]`)).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/66-arrange-menu.png` });
  await arrange(page, "Align Left");
  expect(await bounds(page, "Order")).toMatchObject({ x: 40, y: 180 });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Align Left (Ctrl+Z)");

  // Alt+Shift+C: centre on the primary. Customer, then Place Order (primary).
  await pick(page, "Customer");
  await pick(page, "Place Order", true);
  await page.keyboard.press("Alt+Shift+C");
  expect((await bounds(page, "Customer")).x).toBe(450); // 440 + 140/2 - 120/2

  // Match width from the context menu.
  const b = await bounds(page, "Place Order");
  const at = await screen(page, { x: b.x + 12, y: b.y + b.height - 8 });
  await page.mouse.click(at.x, at.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Arrange ▸" }).hover();
  await page.locator('.menu[data-level="1"]').getByRole("menuitem", { name: "Match Width" }).click();
  expect(await bounds(page, "Customer")).toMatchObject({ width: 140, height: 55 });
});

test("distribute, default size and z-order", async ({ page }) => {
  await loadSample(page);
  // Customer 40, Buyer 240, Place Order 440 (widths 120, 120, 140): nudge Buyer right, then distribute.
  await pick(page, "Buyer");
  for (let i = 0; i < 5; i++) await page.keyboard.press("Shift+ArrowRight");
  expect((await bounds(page, "Buyer")).x).toBe(300);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Move (Ctrl+Z)");
  await pick(page, "Customer", true);
  await pick(page, "Place Order", true);
  await page.keyboard.press("Alt+Shift+H");
  expect((await bounds(page, "Buyer")).x).toBe(240);

  // Default size: Place Order 140 x 60 -> 120 x 55.
  await pick(page, "Place Order");
  await arrange(page, "Default Size");
  expect(await bounds(page, "Place Order")).toMatchObject({ width: 120, height: 55 });

  // Z-order: Ctrl+Shift+F brings the view's first child to the front, Ctrl+Shift+B sends it back.
  const order = () => page.locator("#canvas > svg > g.node").evaluateAll((gs) => gs.map((g) => g.getAttribute("data-name")));
  const topLevel = ["Customer", "Buyer", "Place Order", "Order", "App Server", "Order Service"];
  const first = (await order()).find((n) => topLevel.includes(n ?? ""))!;
  await pick(page, first);
  await page.keyboard.press("Control+Shift+F");
  const front = (await order()).filter((n) => topLevel.includes(n ?? ""));
  expect(front[front.length - 1]).toBe(first);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Bring To Front (Ctrl+Z)");
  await page.keyboard.press("Control+Shift+B");
  expect((await order()).find((n) => topLevel.includes(n ?? ""))).toBe(first);
});

test("arrow keys nudge by 1 px, Shift by the grid size", async ({ page }) => {
  await loadSample(page);
  await pick(page, "Customer");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowDown");
  expect(await bounds(page, "Customer")).toMatchObject({ x: 41, y: 41 });
  await page.keyboard.press("Shift+ArrowLeft");
  expect((await bounds(page, "Customer")).x).toBe(29);
  await page.keyboard.press("Control+z");
  expect((await bounds(page, "Customer")).x).toBe(41);
});

test("resize from any side; the dragged edges snap, the others stay", async ({ page }) => {
  await loadSample(page);
  await pick(page, "Customer");
  await expect(page.locator("#canvas .handle")).toHaveCount(8);
  const handle = page.locator('#canvas .handle[data-dir="nw"]');
  const h = (await handle.boundingBox())!;
  const from = { x: h.x + h.width / 2, y: h.y + h.height / 2 };
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x - 8, from.y - 4, { steps: 3 });
  await page.mouse.move(from.x - 15, from.y - 9, { steps: 3 });
  await page.mouse.up();
  // Raw 25,31 -> grid 24,36; right (160) and bottom (95) edges stay.
  expect(await bounds(page, "Customer")).toEqual({ x: 24, y: 36, width: 136, height: 59 });

  // East edge only: the width changes, x stays.
  const e = (await page.locator('#canvas .handle[data-dir="e"]').boundingBox())!;
  await page.mouse.move(e.x + e.width / 2, e.y + e.height / 2);
  await page.mouse.down();
  await page.mouse.move(e.x + e.width / 2 + 30, e.y + e.height / 2 + 20, { steps: 4 });
  await page.mouse.up();
  const r = await bounds(page, "Customer");
  expect(r).toMatchObject({ x: 24, y: 36, height: 59 });
  expect((r.x + r.width - 1) % 12).toBe(0);
});

test("marquee on the empty canvas selects the figures fully inside; Shift adds", async ({ page }) => {
  await loadSample(page);
  // Around Customer and Buyer (40..360 x 40..95), starting on empty canvas above-left.
  const from = await screen(page, { x: 20, y: 20 });
  const to = await screen(page, { x: 380, y: 110 });
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 3 });
  await page.mouse.move(to.x, to.y, { steps: 3 });
  await expect(page.locator("#canvas rect.marquee")).toHaveCount(1);
  await page.mouse.up();
  await expect(page.locator("#canvas .selection")).toHaveCount(2);
  // Place Order is only partly inside a second marquee (440..580): not taken; Order (440..560 x 180..235) is.
  const a = await screen(page, { x: 420, y: 110 });
  const b = await screen(page, { x: 570, y: 250 });
  await page.keyboard.down("Shift");
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move(b.x, b.y, { steps: 5 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  await expect(page.locator("#canvas .selection")).toHaveCount(3);
  const orderId = await node(page, "Order").getAttribute("data-id");
  await expect(page.locator(`#canvas .selection.primary[data-id="${orderId}"]`)).toHaveCount(1);
  // A plain click on the empty canvas clears it.
  const empty = await screen(page, { x: 900, y: 650 });
  await page.mouse.click(empty.x, empty.y);
  await expect(page.locator("#canvas .selection")).toHaveCount(0);
});
