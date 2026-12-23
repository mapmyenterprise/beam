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

/** Click at a position given in view (SVG) coordinates, holding `key` if given (mouse.click has no modifiers). */
async function clickView(page: Page, x: number, y: number, key?: "Shift" | "Control") {
  const svg = await page.locator("#canvas svg").boundingBox();
  if (key) await page.keyboard.down(key);
  await page.mouse.click(svg!.x + x, svg!.y + y);
  if (key) await page.keyboard.up(key);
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
  await page.locator(".menu").getByRole("menuitem", { name: "Assigned to" }).click();
  // The sample has this relationship already (story 99).
  await page.locator(".reuse-dialog").getByRole("button", { name: "New" }).click();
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
  await page.locator(".menu").getByRole("menuitem", { name: "Assigned to" }).click();
  // The sample has this relationship already (story 99).
  await page.locator(".reuse-dialog").getByRole("button", { name: "New" }).click();
  await expect(page.locator("#tool-connect")).toHaveClass(/active/);
  await expect(page.locator("#hint")).toHaveText("Click the source element (Esc to stop connecting)");
  // A second connection straight away.
  await node(page, "Buyer").click();
  await node(page, "Place Order").click();
  await page.locator(".menu").getByRole("menuitem", { name: "Associated to" }).click();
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
  // The new element's name is being edited (story 94): the first Esc ends that, the next the tool.
  await expect(page.locator(".inline-edit")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(role).toHaveClass(/active/);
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

/** Centre of a figure on the page. */
async function centre(page: Page, name: string) {
  const b = (await node(page, name).first().locator("rect").first().boundingBox())!;
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
}

test("Magic Connector to empty space: relationship, group, element; one undo step (Archi's Create Element)", async ({ page }) => {
  await loadSample(page);
  await page.click("#tool-connect");
  await node(page, "Customer").click();
  await clickView(page, 900, 300);
  const menu = page.locator(".menu");
  await expect(menu.first()).toContainText("Customer → new element");
  // Archi's order and phrases: only what an actor may start, with the type on the right.
  await expect(menu.first().getByRole("menuitem").first()).toHaveText(/^Composed of/);
  await expect(menu.first().getByRole("menuitem", { name: "Influences" })).toBeVisible();
  await menu.first().getByRole("menuitem", { name: "Assigned to" }).hover();
  await menu.nth(1).getByRole("menuitem", { name: "Business" }).hover();
  // Business Role, Interface, Process, … (Archi's isValidRelationship with a new concept): no Business Object.
  await expect(menu.nth(2).getByRole("menuitem", { name: "Business Role" })).toBeVisible();
  await expect(menu.nth(2).getByRole("menuitem", { name: "Business Object" })).toHaveCount(0);
  await page.screenshot({ path: `${SCREENS}/90a-magic-connector-menu.png` });
  await menu.nth(2).getByRole("menuitem", { name: "Business Role" }).click();

  await expect(page.locator("#status")).toContainText("14 elements, 10 relationships");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Create Element (Ctrl+Z)");
  await expect(node(page, "Business Role")).toHaveCount(1);
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
  await expect(page.locator("#inspector")).toContainText("Business Role");
  const g = await node(page, "Business Role")
    .locator("rect")
    .first()
    .evaluate((r) => [r.getAttribute("x"), r.getAttribute("y"), r.getAttribute("width")].map(Number));
  // At the click, Archi's default size (the outline is drawn half a pixel inside).
  expect(g).toEqual([900.5, 300.5, 119]);
  // Its name opens in editing (story 94).
  await expect(page.locator(".inline-edit")).toHaveValue("Business Role");
  await page.screenshot({ path: `${SCREENS}/90a-magic-connector-created.png` });
  await page.keyboard.press("Escape");

  await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
});

test("Magic Connector: Ctrl turns the menu round (element first), a Group takes the new element", async ({ page }) => {
  await loadSample(page);
  await page.click("#tool-connect");
  await node(page, "Customer").click();
  await clickView(page, 900, 300, "Control");
  const menu = page.locator(".menu");
  await expect(menu.first().getByRole("menuitem").first()).toHaveText(/^Strategy/);
  await menu.first().getByRole("menuitem", { name: "Motivation" }).hover();
  await menu.nth(1).getByRole("menuitem", { name: "Stakeholder" }).hover();
  // Actor -> Stakeholder: Assignment, Influence, Association (Archi's matrix).
  await expect(menu.nth(2).getByRole("menuitem")).toHaveText([/^Assigned to/, /^Influences/, /^Associated to/]);
  await menu.nth(2).getByRole("menuitem", { name: "Influences" }).click();
  await expect(node(page, "Stakeholder")).toHaveCount(1);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Create Element (Ctrl+Z)");

  // Into the Group "Strategy": the menu also offers the plain line.
  await page.click("#tool-connect");
  await node(page, "Customer").click();
  const group = await node(page, "Strategy").locator("rect").first().boundingBox();
  await page.mouse.click(group!.x + 40, group!.y + 50);
  await expect(menu.first().getByRole("menuitem").first()).toHaveText(/^Connection/);
  await menu.first().getByRole("menuitem", { name: "Associated to" }).hover();
  await menu.nth(1).getByRole("menuitem", { name: "Other" }).hover();
  await menu.nth(2).getByRole("menuitem", { name: "Grouping" }).click();
  await expect(node(page, "Grouping")).toHaveCount(1);
  // Nested in the Group: drawn inside it.
  const inner = await node(page, "Grouping").locator("rect").first().boundingBox();
  expect(inner!.x).toBeGreaterThan(group!.x);
  expect(inner!.y).toBeGreaterThan(group!.y);
});

test("Magic Connector between two elements offers both directions; a drag works too", async ({ page }) => {
  await loadSample(page);
  await page.click("#tool-connect");
  await node(page, "Place Order").click();
  await node(page, "Customer").click();
  const menu = page.locator(".menu");
  await expect(menu.locator("hr")).toHaveCount(1);
  await menu.getByRole("menuitem", { name: "Has Assigned" }).click();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Assignment (Ctrl+Z)");
  // Created the other way: Customer -> Place Order.
  await expect(page.locator("#inspector .insp-ends")).toContainText("Customer → Place Order");

  // Press on Buyer, drag to Order, release: the same menu (Beam; Archi needs a second click).
  await page.click("#tool-connect");
  const [buyer, order] = [await centre(page, "Buyer"), await centre(page, "Order")];
  await page.mouse.move(buyer.x, buyer.y);
  await page.mouse.down();
  await page.mouse.move(order.x, order.y, { steps: 6 });
  await expect(page.locator("svg line.reconnect-preview")).toHaveCount(1);
  await page.mouse.up();
  await expect(menu).toContainText("Buyer → Order");
  await page.keyboard.press("Escape");
  await expect(page.locator("#tool-select")).toHaveClass(/active/);
});
