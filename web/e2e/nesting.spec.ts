// UI tests for nesting: dragging objects into and out of containers, and ARM (Archi's "Nested
// Elements Relationship" dialog). The model side is oracle-tested in crates/archimate-core/tests/nest_oracle.rs.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

// These tests check exact positions after dragging, so snapping (on by default, as in Archi) is
// switched off here; canvas.spec.ts covers snapping.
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

/** Model geometry in view coordinates (`data-bounds`; figures are drawn half a pixel in). */
async function geom(page: Page, name: string) {
  const [x, y, width, height] = ((await node(page, name).first().getAttribute("data-bounds")) ?? "").split(" ").map(Number);
  return { x, y, width, height };
}

async function counts(page: Page) {
  const text = (await page.locator("#status").textContent()) ?? "";
  const m = text.match(/(\d+) elements, (\d+) relationships/);
  return { elements: Number(m?.[1]), relationships: Number(m?.[2]) };
}

/**
 * Press on `name` (at its centre, or `grab` from its top-left) and release at view coordinates
 * (x, y); `during` runs before release.
 */
async function dragTo(page: Page, name: string, x: number, y: number, during?: () => Promise<void>, grab?: { x: number; y: number }) {
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  const g = await geom(page, name);
  const from = grab ?? { x: g.width / 2, y: g.height / 2 };
  await page.mouse.move(svg.x + g.x + from.x, svg.y + g.y + from.y);
  await page.mouse.down();
  await page.mouse.move(svg.x + x, svg.y + y, { steps: 10 });
  await during?.();
  await page.mouse.up();
}

const dialog = (page: Page) => page.locator("dialog.nest-dialog");

test("drag an element into another: ARM offers the relationship, all in one undo step", async ({ page }) => {
  await loadSample(page);
  const customer = await geom(page, "Customer");

  await dragTo(page, "Place Order", customer.x + 60, customer.y + 27, async () => {
    // Feedback: the container the drop would nest into is outlined.
    const t = page.locator("svg .nest-target");
    await expect(t).toHaveCount(1);
    expect(Number(await t.getAttribute("x"))).toBe(customer.x - 3);
  });

  await expect(dialog(page)).toBeVisible();
  await expect(dialog(page)).toContainText("between 'Customer' and 'Place Order'");
  await expect(dialog(page).locator("select")).toHaveValue("AssignmentRelationship");
  await page.screenshot({ path: `${SCREENS}/nest-01-dialog.png` });
  await dialog(page).getByRole("button", { name: "OK" }).click();
  await expect(dialog(page)).toHaveCount(0);

  expect(await counts(page)).toEqual({ elements: 13, relationships: 10 });
  // Nested at the container's origin (negative positions are clamped inside a container).
  const nested = await geom(page, "Place Order");
  expect([nested.x, nested.y]).toEqual([customer.x, customer.y]);
  // The new Assignment Customer -> Place Order is a nested connection, so it isn't drawn.
  await expect(page.locator("svg g.conn")).toHaveCount(6);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Move (Ctrl+Z)");
  await page.screenshot({ path: `${SCREENS}/nest-02-nested.png` });

  await page.keyboard.press("Control+z");
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
  expect(await geom(page, "Place Order")).toMatchObject({ x: 440, y: 40 });
  await page.keyboard.press("Control+y");
  expect(await counts(page)).toEqual({ elements: 13, relationships: 10 });

  // Keep what Beam wrote, for loading in real Archi (tests/probe-nesting.ajs).
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  await download.saveAs("../tests/models/beam-nested.archimate");
});

test("declining the dialog still nests, without a relationship", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item.view", { hasText: "Second View" }).click();
  const sales = await geom(page, "Sales");
  await dragTo(page, "Grow Revenue", sales.x + 60, sales.y + 27);
  await expect(dialog(page)).toContainText("between 'Sales' and 'Grow Revenue'");
  await expect(dialog(page).locator("select")).toHaveValue("RealizationRelationship");
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
  const goal = await geom(page, "Grow Revenue");
  expect([goal.x, goal.y]).toEqual([sales.x, sales.y]);
});

test("drag out of a container onto the view: the nested connection appears", async ({ page }) => {
  await loadSample(page);
  await expect(page.locator("svg g.conn")).toHaveCount(6);
  // Grab below the Shop App -> Order Service connection, which crosses Runtime.
  await dragTo(page, "Runtime", 560, 600, undefined, { x: 20, y: 50 });
  await expect(dialog(page)).toHaveCount(0);
  // App Server -> Runtime (Composition) is no longer parent -> child, so Archi draws it.
  await expect(page.locator("svg g.conn")).toHaveCount(7);
  expect(await geom(page, "Runtime")).toMatchObject({ x: 540, y: 550 });
  await page.screenshot({ path: `${SCREENS}/nest-03-unnested.png` });
  await page.keyboard.press("Control+z");
  await expect(page.locator("svg g.conn")).toHaveCount(6);
});

test("drag into a group: no relationship dialog", async ({ page }) => {
  await loadSample(page);
  const group = await geom(page, "Strategy");
  await dragTo(page, "Customer", group.x + 220, group.y + 60); // keeps the group centre free to grab
  await expect(dialog(page)).toHaveCount(0);
  const c = await geom(page, "Customer");
  expect(c.x).toBeGreaterThanOrEqual(group.x);
  expect(c.y).toBeGreaterThanOrEqual(group.y);
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
  // Moving the group moves the nested element along.
  await dragTo(page, "Strategy", group.x + group.width / 2 + 100, group.y + group.height / 2 + 20);
  expect(await geom(page, "Customer")).toMatchObject({ x: c.x + 100, y: c.y + 20 });
});

test("a new element placed inside an element gets the chosen relationship", async ({ page }) => {
  await loadSample(page);
  const server = await geom(page, "App Server");
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  await page.click(`#palette .palette-item[data-kind="SystemSoftware"]`);
  await page.mouse.click(svg.x + server.x + 30, svg.y + server.y + 120);
  await expect(dialog(page)).toContainText("between 'App Server' and 'System Software'");
  const options = await dialog(page).locator("select option").allTextContents();
  expect(options).toEqual(["(none)", "Composition", "Aggregation", "Assignment", "Realization"]);
  await dialog(page).locator("select").selectOption("AssignmentRelationship");
  await dialog(page).getByRole("button", { name: "OK" }).click();
  expect(await counts(page)).toEqual({ elements: 14, relationships: 10 });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New System Software (Ctrl+Z)");
  await expect(page.locator(".inline-edit")).toBeFocused();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+z");
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
});
