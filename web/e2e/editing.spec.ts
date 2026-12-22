// UI tests for viewing and editing. The model logic itself is oracle-tested against real Archi in
// Rust (crates/archimate-core/tests); these check that the canvas drives it correctly.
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

/** Diagram node whose label is exactly `name` (labels may wrap over several text lines). */
function node(page: Page, name: string) {
  return page.locator(`svg g.node[data-name="${name}"]`);
}

async function box(page: Page, name: string) {
  const b = await node(page, name).first().boundingBox();
  if (!b) throw new Error(`no box for ${name}`);
  return b;
}

/** Geometry in view coordinates, read from the figure itself (bounding boxes include the hover outline). */
async function geom(page: Page, name: string) {
  return node(page, name)
    .first()
    .locator("rect")
    .first()
    .evaluate((r) => ({
      x: Number(r.getAttribute("x")),
      y: Number(r.getAttribute("y")),
      width: Number(r.getAttribute("width")),
      height: Number(r.getAttribute("height")),
    }));
}

/** Click at a position given in view (SVG) coordinates. */
async function clickView(page: Page, x: number, y: number) {
  const svg = await page.locator("#canvas svg").boundingBox();
  await page.mouse.click(svg!.x + x, svg!.y + y);
}

async function counts(page: Page) {
  const text = (await page.locator("#status").textContent()) ?? "";
  const m = text.match(/(\d+) elements, (\d+) relationships/);
  return { elements: Number(m?.[1]), relationships: Number(m?.[2]) };
}

test("renders the sample model", async ({ page }) => {
  await loadSample(page);
  await expect(page.locator("svg g.node")).toHaveCount(11);
  await expect(page.locator("svg g.conn")).toHaveCount(6); // the nested Composition App Server -> Runtime is hidden, as in Archi
  await expect(node(page, "Shop App")).toBeVisible();
  await expect(page.locator(".problems")).toHaveCount(0);
  await page.screenshot({ path: `${SCREENS}/01-sample.png` });
});

test("create an element from the palette, then undo and redo", async ({ page }) => {
  await loadSample(page);
  await page.click(`#palette .palette-item[data-kind="BusinessService"]`);
  await expect(page.locator("#hint")).toContainText("Click on the view to place a Business Service");
  await clickView(page, 900, 120);

  await expect(node(page, "Business Service")).toHaveCount(1);
  expect(await counts(page)).toEqual({ elements: 14, relationships: 9 });
  await expect(page).toHaveTitle(/^• /);
  await expect(page.locator("#tree")).toContainText("Business Service");

  await page.keyboard.press("Control+z");
  await expect(node(page, "Business Service")).toHaveCount(0);
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
  await expect(page).not.toHaveTitle(/^• /);

  await page.keyboard.press("Control+y");
  await expect(node(page, "Business Service")).toHaveCount(1);
});

test("nest a new element by clicking inside a container", async ({ page }) => {
  await loadSample(page);
  const server = await box(page, "App Server");
  await page.click(`#palette .palette-item[data-kind="Device"]`);
  await page.mouse.click(server.x + 30, server.y + server.height - 50);
  // Nesting into an element asks for a relationship (ARM); decline it here, see nesting.spec.ts.
  await page.locator("dialog.nest-dialog").getByRole("button", { name: "None" }).click();
  const device = await geom(page, "Device");
  const serverGeom = await geom(page, "App Server");
  expect(device.x).toBeGreaterThan(serverGeom.x);
  expect(device.y).toBeGreaterThan(serverGeom.y);

  // Moving the container moves the nested element with it.
  await page.mouse.move(server.x + server.width - 15, server.y + 10);
  await page.mouse.down();
  await page.mouse.move(server.x + server.width + 85, server.y + 30, { steps: 5 });
  await page.mouse.up();
  const moved = await geom(page, "Device");
  expect(moved.x - device.x).toBe(100);
  expect(moved.y - device.y).toBe(20);
});

test("drag to move and resize with the handle, each one undo step", async ({ page }) => {
  await loadSample(page);
  const before = await geom(page, "Customer");
  const b = await box(page, "Customer");
  await page.mouse.move(b.x + 20, b.y + 10);
  await page.mouse.down();
  await page.mouse.move(b.x + 120, b.y + 70, { steps: 8 });
  await page.mouse.up();
  const after = await geom(page, "Customer");
  expect(after.x - before.x).toBe(100);
  expect(after.y - before.y).toBe(60);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Move (Ctrl+Z)");

  // The moved element is selected, so its resize handle is shown.
  const handle = page.locator(`svg .handle[data-dir="se"]`);
  const h = await handle.boundingBox();
  await page.mouse.move(h!.x + 4, h!.y + 4);
  await page.mouse.down();
  await page.mouse.move(h!.x + 84, h!.y + 44, { steps: 5 });
  await page.mouse.up();
  const resized = await geom(page, "Customer");
  expect(resized.width - after.width).toBe(80);
  expect(resized.height - after.height).toBe(40);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Resize (Ctrl+Z)");

  await page.click("#undo");
  await page.click("#undo");
  expect(await geom(page, "Customer")).toEqual(before);
});

test("connect offers only the relationship types Archi allows", async ({ page }) => {
  await loadSample(page);
  await page.click("#tool-connect");

  // Customer (actor) -> Buyer (role): Assignment is allowed, Influence is not.
  await node(page, "Customer").click();
  await node(page, "Buyer").click();
  const menu = page.locator(".menu");
  await expect(menu).toBeVisible();
  await expect(menu.locator("button", { hasText: "Assignment" })).toBeVisible();
  await expect(menu.locator("button", { hasText: "Influence" })).toHaveCount(0);
  await page.screenshot({ path: `${SCREENS}/02-connect-menu.png` });
  await page.keyboard.press("Escape");

  // Create Place Order -> new Business Service as Realization.
  await page.click(`#palette .palette-item[data-kind="BusinessService"]`);
  await clickView(page, 900, 120);
  await page.click("#tool-connect");
  await node(page, "Place Order").click();
  await node(page, "Business Service").click();
  // Archi's Magic Connector: the phrases (type on the right), then the other direction.
  await expect(menu.getByRole("menuitem")).toHaveText([
    /^Realizes/,
    /^Serves/,
    /^Triggers/,
    /^Flows to/,
    /^Associated to/,
    /^Served by/,
    /^Triggered by/,
    /^Flows from/,
    /^Associated from/,
  ]);
  await menu.locator("button", { hasText: "Realization" }).click();

  await expect(page.locator("svg g.conn")).toHaveCount(7);
  expect(await counts(page)).toEqual({ elements: 14, relationships: 10 });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Realization (Ctrl+Z)");
  await expect(page.locator(".problems")).toHaveCount(0);
});

test("delete from view keeps the model, delete from model cascades", async ({ page }) => {
  await loadSample(page);
  await node(page, "Order").click();
  await page.keyboard.press("Delete");
  await expect(node(page, "Order")).toHaveCount(0);
  await expect(page.locator("svg g.conn")).toHaveCount(5);
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
  await page.keyboard.press("Control+z");

  // Place Order has 4 relationships in the model (assignment, access, serving, triggering).
  page.once("dialog", (d) => d.accept());
  await node(page, "Place Order").click();
  await page.keyboard.press("Shift+Delete");
  await expect(node(page, "Place Order")).toHaveCount(0);
  expect(await counts(page)).toEqual({ elements: 12, relationships: 5 });
  await expect(page.locator("svg g.conn")).toHaveCount(2);
  await page.screenshot({ path: `${SCREENS}/03-after-delete-from-model.png` });

  await page.keyboard.press("Control+z");
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
  await expect(page.locator("svg g.conn")).toHaveCount(6);
});

test("rename by double-click", async ({ page }) => {
  await loadSample(page);
  page.once("dialog", (d) => d.accept("Client"));
  await node(page, "Customer").dblclick();
  await expect(node(page, "Client")).toHaveCount(1);
  await expect(page.locator("#tree")).toContainText("Client");
});

test("drag an element from the tree onto a view", async ({ page }) => {
  await loadSample(page);
  // "Grow Revenue" is only on the second view.
  await expect(node(page, "Grow Revenue")).toHaveCount(0);
  const item = page.locator("#tree .item", { hasText: /^Grow Revenue$/ });
  await item.dragTo(page.locator("#canvas svg"), { targetPosition: { x: 950, y: 300 } });
  await expect(node(page, "Grow Revenue")).toHaveCount(1);
  expect(await counts(page)).toEqual({ elements: 13, relationships: 9 });
});

test("invalid relationships in a loaded file are listed and drawn red", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready."); // the file input listens only from then on
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="Forged" id="m" version="5.0.0">
  <folder name="Business" id="f1" type="business">
    <element xsi:type="archimate:BusinessObject" name="Obj" id="obj"/>
    <element xsi:type="archimate:BusinessActor" name="Actor" id="actor"/>
  </folder>
  <folder name="Relations" id="f2" type="relations">
    <element xsi:type="archimate:TriggeringRelationship" id="bad" source="obj" target="actor"/>
  </folder>
  <folder name="Views" id="f3" type="diagrams">
    <element xsi:type="archimate:ArchimateDiagramModel" name="V" id="v">
      <child xsi:type="archimate:DiagramObject" id="d1" archimateElement="obj">
        <bounds x="20" y="20" width="120" height="55"/>
        <sourceConnection xsi:type="archimate:Connection" id="c1" source="d1" target="d2" archimateRelationship="bad"/>
      </child>
      <child xsi:type="archimate:DiagramObject" id="d2" archimateElement="actor">
        <bounds x="300" y="20" width="120" height="55"/>
      </child>
    </element>
  </folder>
</archimate:model>`;
  await page.setInputFiles("#file", { name: "forged.archimate", mimeType: "application/xml", buffer: Buffer.from(xml) });
  await expect(page.locator("#status")).toContainText("⚠ 1 invalid relationship");
  await expect(page.locator(".problems summary")).toHaveText("Problems (1)");
  await expect(page.locator(".problems")).toContainText("Triggering: Obj → Actor");
  await expect(page.locator("svg g.conn.invalid")).toHaveCount(1);
});

test("save downloads the edited model and clears the unsaved marker", async ({ page }) => {
  await loadSample(page);
  await page.click(`#palette .palette-item[data-kind="Goal"]`);
  await clickView(page, 900, 120);
  await expect(page).toHaveTitle(/^• /);

  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  expect(download.suggestedFilename()).toBe("basic.archimate");
  const fs = await import("node:fs/promises");
  const xml = await fs.readFile(await download.path(), "utf8");
  expect(xml).toContain('xsi:type="archimate:Goal" name="Goal"');
  await expect(page).not.toHaveTitle(/^• /);
});
