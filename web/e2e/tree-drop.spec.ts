// Dropping model tree items on a view (story 98) and showing existing relationships again when
// connecting (story 99). What is added is oracle-tested in the core (tests/tree_drop_oracle.rs);
// here: the drag carries the whole selection, Ctrl, the nesting dialog, the reuse dialog.
import { writeFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const row = (page: Page, name: RegExp) => page.locator("#tree .item", { hasText: name });
const conns = (page: Page) => page.locator("#canvas svg g.conn");
const undoTitle = (page: Page) => page.locator("#undo");
async function box(page: Page, name: string) {
  const [x, y, width, height] = (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);
  return { x, y, width, height };
}

/** Drag a tree row to a point of the view (view coordinates at 100 %). */
async function drop(page: Page, name: RegExp, x: number, y: number) {
  await row(page, name).dragTo(page.locator("#canvas svg"), { targetPosition: { x, y } });
}

async function newView(page: Page) {
  await page.locator("#tree summary", { hasText: /^Views/ }).click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: /^New/ }).first().hover();
  await page.locator(".menu").getByRole("menuitem", { name: /View/ }).last().click();
  await page.keyboard.press("Enter");
  await expect(page.locator("#canvas svg g.node")).toHaveCount(0);
}

test("several elements land in Archi's grid, connected to each other; one undo step", async ({ page }) => {
  await loadSample(page);
  await newView(page);
  // Clicked in another order than the tree's: the tree's order counts.
  await row(page, /^Place Order$/).click({ modifiers: ["Control"] });
  await row(page, /^Order$/).click({ modifiers: ["Control"] });
  await row(page, /^Customer$/).click({ modifiers: ["Control"] });
  await row(page, /^Buyer$/).click({ modifiers: ["Control"] });
  await drop(page, /^Customer$/, 60, 40);
  await expect(page.locator("#canvas svg g.node")).toHaveCount(4);
  const at = async (name: string) => [(await box(page, name)).x, (await box(page, name)).y];
  const [x, y] = await at("Buyer");
  expect([x, y]).toEqual([60, 40]);
  expect(await at("Customer")).toEqual([x + 150, y]);
  expect(await at("Order")).toEqual([x + 300, y]);
  expect(await at("Place Order")).toEqual([x, y + 100]);
  // Customer → Buyer → Place Order → Order.
  await expect(conns(page)).toHaveCount(3);
  await expect(page.locator("#canvas .selection")).toHaveCount(4);
  await page.screenshot({ path: `${SCREENS}/98-drop-elements.png` });
  await expect(undoTitle(page)).toHaveAttribute("title", "Undo Add Elements (Ctrl+Z)");
  await page.keyboard.press("Control+z");
  await expect(page.locator("#canvas svg g.node")).toHaveCount(0);
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
});

test("with Ctrl held no connections are added; a relationship brings its ends, a view a reference", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item.view", { hasText: "Second View" }).click();
  const before = await page.locator("#canvas svg g.node").count();
  const lines = await conns(page).count();

  // Playwright's mouse sends the held key with the drop.
  await row(page, /^Customer$/).hover();
  await page.mouse.down();
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  await page.mouse.move(svg.x + 500, svg.y + 300, { steps: 5 });
  await page.mouse.up();
  await expect(node(page, "Customer")).toHaveCount(1);
  await row(page, /^Buyer$/).hover();
  await page.mouse.down();
  await page.mouse.move(svg.x + 700, svg.y + 300, { steps: 5 });
  await page.keyboard.down("Control");
  await page.mouse.move(svg.x + 700, svg.y + 302);
  await page.mouse.up();
  await page.keyboard.up("Control");
  await expect(node(page, "Buyer")).toHaveCount(1);
  await expect(conns(page)).toHaveCount(lines);

  // The relationship between them, then one whose ends are both missing.
  await drop(page, /^Assignment relation/, 500, 500);
  await expect(conns(page)).toHaveCount(lines + 1);
  await expect(page.locator("#canvas svg g.node")).toHaveCount(before + 2);
  await drop(page, /^Realization relation \(Shop App/, 500, 450);
  await expect(node(page, "Shop App")).toHaveCount(1);
  await expect(node(page, "Order Service")).toHaveCount(1);
  await expect(conns(page)).toHaveCount(lines + 2);

  // A view from the tree: in the middle of the canvas a view reference.
  await row(page, /^Main View$/).dragTo(page.locator("#canvas"), { targetPosition: { x: 480, y: 400 } });
  await expect(node(page, "Main View")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/98-drop-relation-view.png` });
});

test("several elements into an element ask for their relationships", async ({ page }) => {
  await loadSample(page);
  const strategy = await box(page, "Order Service");
  await row(page, /^Order Record$/).click({ modifiers: ["Control"] });
  await row(page, /^Shop Rollout$/).click({ modifiers: ["Control"] });
  // Onto the service: Archi asks about each element with possible relationships.
  await drop(page, /^Order Record$/, strategy.x + 20, strategy.y + 40);
  const dialog = page.locator(".nest-dialog");
  await expect(dialog).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/98-drop-nesting.png` });
  const asked = await dialog.locator("select").count();
  expect(asked).toBeGreaterThan(0);
  await dialog.getByRole("button", { name: "OK" }).click();
  await expect(node(page, "Order Record")).toHaveCount(1);
  await expect(page.locator("#status")).toContainText(`${9 + asked} relationships`);
  await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
  await expect(node(page, "Order Record")).toHaveCount(0);
});

test("connecting offers the relationship that is already there", async ({ page }) => {
  await loadSample(page);
  const connect = async () => {
    await page.click("#tool-connect");
    await node(page, "Customer").click();
    await node(page, "Buyer").click();
    await page.locator(".menu").getByRole("menuitem", { name: "Assigned to" }).click();
  };
  const lines = await conns(page).count();
  await connect();
  const dialog = page.locator(".reuse-dialog");
  await expect(dialog).toContainText("already exists between 'Customer' and 'Buyer'");
  await expect(dialog.locator("option")).toHaveText(["Assignment relation"]);
  await page.screenshot({ path: `${SCREENS}/99-reuse-dialog.png` });
  await dialog.getByRole("button", { name: "Select" }).click();
  await expect(conns(page)).toHaveCount(lines + 1);
  await expect(page.locator("#status")).toContainText("9 relationships");
  // For the Archi probe (tests/probe-tree-drop.ajs): one relationship, two connections.
  const [file] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const chunks: Buffer[] = [];
  for await (const c of await file.createReadStream()) chunks.push(c as Buffer);
  writeFileSync("test-results/reuse-relationship.archimate", Buffer.concat(chunks));

  // Undo takes only the connection away.
  await page.keyboard.press("Control+z");
  await expect(conns(page)).toHaveCount(lines);
  await expect(page.locator("#status")).toContainText("9 relationships");

  // Esc: nothing. New: another relationship, which the next time is offered too.
  await connect();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(conns(page)).toHaveCount(lines);
  await connect();
  await dialog.getByRole("button", { name: "New" }).click();
  await expect(page.locator("#status")).toContainText("10 relationships");
  await connect();
  await expect(dialog.locator("option")).toHaveCount(2);
  await dialog.locator("option").nth(1).dblclick();
  await expect(conns(page)).toHaveCount(lines + 2);
  await expect(page.locator("#status")).toContainText("10 relationships");
});
