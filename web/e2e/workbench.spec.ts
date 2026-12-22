// The workbench around the view: inspector (properties, documentation, appearance), palette,
// search & filter, context menus, live connections while dragging, bendpoint editing.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`svg g.node[data-name="${name}"]`);

async function svgOrigin(page: Page) {
  return (await page.locator("#canvas svg").boundingBox())!;
}

/** Polyline points of every connection, keyed by id. */
async function connectionPoints(page: Page) {
  return page.locator("svg .conn-hit").evaluateAll((hits) => Object.fromEntries(hits.map((h) => [h.getAttribute("data-id"), h.getAttribute("points")])));
}

/** Click the middle of the first segment of a connection that touches `name`'s figure. */
async function clickConnectionOf(page: Page, name: string, button: "left" | "right" = "left") {
  const bounds = (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);
  const hits = await page.locator("svg .conn-hit").evaluateAll((els) =>
    els.map((e) => ({
      id: e.getAttribute("data-id")!,
      pts: e
        .getAttribute("points")!
        .split(" ")
        .map((p) => p.split(",").map(Number)),
    })),
  );
  const [x, y, w, h] = bounds;
  const touches = (p: number[]) => p[0] >= x - 1 && p[0] <= x + w + 1 && p[1] >= y - 1 && p[1] <= y + h + 1;
  const c = hits.find((c) => touches(c.pts[0]) || touches(c.pts[c.pts.length - 1]))!;
  const o = await svgOrigin(page);
  const [a, b] = [c.pts[0], c.pts[1]];
  await page.mouse.click(o.x + (a[0] + b[0]) / 2, o.y + (a[1] + b[1]) / 2, { button });
  return c.id;
}

test("layout: model tree left, palette right, inspector below", async ({ page }) => {
  await loadSample(page);
  const [tree, canvas, palette, inspector] = await Promise.all(["#sidebar", "#canvas", "#palette", "#inspector"].map((s) => page.locator(s).boundingBox()));
  expect(tree!.x).toBeLessThan(canvas!.x);
  expect(palette!.x).toBeGreaterThan(canvas!.x + canvas!.width - 1);
  expect(inspector!.y).toBeGreaterThan(canvas!.y + canvas!.height - 1);
  await expect(page.locator("#palette .palette-item")).toHaveCount(63); // 61 element types + Note + Group
  await expect(page.locator("#palette .palette-item svg.icon")).toHaveCount(63);
  // With nothing selected the inspector shows the view.
  await expect(page.locator("#inspector .insp-head")).toContainText("Main View");
  await page.screenshot({ path: `${SCREENS}/10-workbench.png` });
});

test("left click shows the element in the inspector; edit name, documentation and properties", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  const insp = page.locator("#inspector");
  await expect(insp.locator(".insp-head")).toContainText("Customer");
  await expect(insp.locator(".insp-head")).toContainText("Business Actor");
  await expect(insp.locator(".insp-rel")).toContainText("Buyer");

  await insp.locator('[data-field="doc"]').fill("Buys things");
  await insp.locator('[data-field="name"]').click(); // blur commits
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Documentation (Ctrl+Z)");

  await insp.getByRole("button", { name: "+ New property" }).click();
  await expect(insp.locator('[data-field="key-0"]')).toBeFocused();
  await page.keyboard.type("Owner");
  await page.keyboard.press("Tab");
  await expect(insp.locator('[data-field="value-0"]')).toBeFocused();
  await page.keyboard.type("Sales");
  await page.keyboard.press("Enter");
  await expect(insp.locator('[data-field="value-0"]')).toHaveValue("Sales");
  await expect(insp.locator('[data-field="key-0"]')).toHaveValue("Owner");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Set Property Value (Ctrl+Z)");

  await insp.locator('[data-field="name"]').fill("Client");
  await insp.locator('[data-field="name"]').press("Enter");
  await expect(node(page, "Client")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/11-inspector-element.png` });

  // Saved file carries them.
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const xml = await (await import("node:fs/promises")).readFile(await download.path(), "utf8");
  expect(xml).toContain("<documentation>Buys things</documentation>");
  expect(xml).toContain('<property key="Owner" value="Sales"/>');
});

test("a property's name and value left before the first commit runs are both kept", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  const insp = page.locator("#inspector");
  await insp.getByRole("button", { name: "+ New property" }).click();
  await expect(insp.locator('[data-field="key-0"]')).toBeFocused();
  // A fast typist on a slow machine: both fields blur before the deferred commit of the name.
  await page.evaluate(() => {
    const at = (field: string) => document.querySelector<HTMLInputElement>(`#inspector [data-field="${field}"]`)!;
    at("key-0").value = "Owner";
    at("value-0").focus();
    at("value-0").value = "Sales";
    at("value-0").blur();
  });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Set Property Value (Ctrl+Z)");
  await expect(insp.locator('[data-field="key-0"]')).toHaveValue("Owner");
  await expect(insp.locator('[data-field="value-0"]')).toHaveValue("Sales");
});

test("clicking a relationship shows it in the inspector", async ({ page }) => {
  await loadSample(page);
  await clickConnectionOf(page, "Customer");
  // Source → target links of the relationship, and the connection's appearance.
  await expect(page.locator("#inspector .insp-ends")).toContainText("Customer");
  await expect(page.locator("#inspector .insp-appear")).toContainText("Bendpoints");
});

test("the model itself: name, purpose, properties", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item.model").click();
  const insp = page.locator("#inspector");
  await expect(insp.locator(".insp-head")).toContainText("Fixture Basic");
  await insp.locator('[data-field="purpose"]').fill("Shop architecture");
  await insp.locator('[data-field="purpose"]').press("Control+Enter");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Purpose (Ctrl+Z)");
});

test("search and filter find elements, relationships and properties", async ({ page }) => {
  await loadSample(page);
  await node(page, "Order").click();
  await page.locator("#inspector").getByRole("button", { name: "+ New property" }).click();
  await page.keyboard.type("Owner");
  await page.keyboard.press("Tab");
  await page.keyboard.type("Logistics");
  await page.keyboard.press("Enter");
  await expect(page.locator('#inspector [data-field="value-0"]')).toHaveValue("Logistics");

  await page.fill("#search", "order");
  for (const name of ["Order", "Place Order", "Order Service", "Order Record"]) {
    await expect(page.locator("#results .item .name", { hasText: new RegExp(`^${name}$`) })).toHaveCount(1);
  }
  await expect(page.locator("#tree")).toBeHidden();

  await page.fill("#search", "logistics");
  await expect(page.locator("#results .item")).toHaveCount(1);
  await expect(page.locator("#results .item .detail")).toHaveText("Owner = Logistics");

  await page.fill("#search", "");
  await page.click("#filter-toggle");
  await page.selectOption("#f-key", "Owner");
  await expect(page.locator("#results .item")).toHaveCount(1);
  await page.selectOption("#f-key", "");
  await page.selectOption("#f-scope", "views");
  await expect(page.locator("#results .item")).toHaveCount(2);
  await page.screenshot({ path: `${SCREENS}/12-search-filter.png` });

  // A result opens in the inspector.
  await page.locator("#results .item", { hasText: "Second View" }).click();
  await expect(page.locator("#inspector .insp-head")).toContainText("Second View");
  await page.click("#f-clear");
  await expect(page.locator("#tree")).toBeVisible();
});

test("right click opens the context menu on elements, relationships, the view and the tree", async ({ page }) => {
  await loadSample(page);
  await node(page, "Order").click({ button: "right" });
  const menu = page.locator(".menu");
  await expect(menu.getByRole("menuitem")).toContainText([
    "Rename…",
    "Properties",
    "Select in Model Tree",
    "Connect from Here…",
    "Delete from View",
    "Delete from Model",
  ]);
  await page.screenshot({ path: `${SCREENS}/13-context-menu.png` });
  await menu.getByRole("menuitem", { name: "Delete from View" }).click();
  await expect(node(page, "Order")).toHaveCount(0);
  await page.keyboard.press("Control+z");

  await clickConnectionOf(page, "Customer", "right");
  await expect(menu.getByRole("menuitem", { name: "Remove All Bendpoints" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Rename…" })).toBeEnabled();
  await page.keyboard.press("Escape");

  const o = await svgOrigin(page);
  await page.mouse.click(o.x + 880, o.y + 140, { button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Select All" })).toBeVisible();
  await page.keyboard.press("Escape");

  await page.locator("#tree .item", { hasText: /^Grow Revenue$/ }).click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Delete from Model" })).toBeVisible();
  await menu.getByRole("menuitem", { name: "Properties" }).click();
  await expect(page.locator("#inspector .insp-head")).toContainText("Grow Revenue");
});

test("connections follow while an element is dragged", async ({ page }) => {
  await loadSample(page);
  const before = await connectionPoints(page);
  const b = (await node(page, "Customer").boundingBox())!;
  await page.mouse.move(b.x + 20, b.y + 10);
  await page.mouse.down();
  await page.mouse.move(b.x + 60, b.y + 160, { steps: 6 });
  // Still dragging: the attached connections have been re-routed already.
  const during = await connectionPoints(page);
  const changed = Object.keys(before).filter((id) => before[id] !== during[id]);
  expect(changed.length).toBeGreaterThan(0);
  await page.screenshot({ path: `${SCREENS}/14-drag-live-connections.png` });
  await page.mouse.up();
  const after = await connectionPoints(page);
  for (const id of changed) expect(after[id]).toBe(during[id]);
});

test("bendpoints: drag out of a segment, move, remove", async ({ page }) => {
  await loadSample(page);
  const conn = await clickConnectionOf(page, "Customer");
  const mid = (await page.locator("svg .bend-new").first().boundingBox())!;
  await page.mouse.move(mid.x + mid.width / 2, mid.y + mid.height / 2);
  await page.mouse.down();
  await page.mouse.move(mid.x + 40, mid.y + 80, { steps: 5 });
  await page.mouse.up();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Create Bendpoint (Ctrl+Z)");
  await expect(page.locator(`svg .conn-hit[data-id="${conn}"]`)).toHaveAttribute("points", /^\S+ \S+ \S+$/);
  await expect(page.locator("svg .bend")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/15-bendpoint.png` });

  const bp = (await page.locator("svg .bend").boundingBox())!;
  await page.mouse.move(bp.x + 3, bp.y + 3);
  await page.mouse.down();
  await page.mouse.move(bp.x + 33, bp.y + 3, { steps: 4 });
  await page.mouse.up();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Move Bendpoint (Ctrl+Z)");

  const bp2 = (await page.locator("svg .bend").boundingBox())!;
  await page.mouse.click(bp2.x + 3, bp2.y + 3, { button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Remove Bendpoint" }).click();
  await expect(page.locator(`svg .conn-hit[data-id="${conn}"]`)).toHaveAttribute("points", /^\S+ \S+$/);
});

test("appearance: fill colour, figure type, back to default", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  const insp = page.locator("#inspector");
  await insp.locator('[data-field="fillColor"]').fill("#ff8080");
  await expect(node(page, "Customer").locator("[fill='#ff8080']").first()).toBeVisible();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Fill Colour (Ctrl+Z)");
  await insp.locator('[data-field="type"]').selectOption("1");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Figure (Ctrl+Z)");
  await insp.locator(".insp-appear").getByRole("button", { name: "Default" }).first().click();
  await expect(node(page, "Customer").locator("[fill='#ff8080']")).toHaveCount(0);
  await page.screenshot({ path: `${SCREENS}/16-appearance.png` });
});

test("drag a new element from the palette onto the view", async ({ page }) => {
  await loadSample(page);
  await page.locator('#palette .palette-item[data-kind="Requirement"]').dragTo(page.locator("#canvas svg"), { targetPosition: { x: 950, y: 420 } });
  await expect(node(page, "Requirement")).toHaveCount(1);
  await expect(page.locator("#inspector .insp-head")).toContainText("Requirement");
});

test("side panels and inspector are resizable; sizes are remembered", async ({ page }) => {
  await loadSample(page);
  const width = async (sel: string) => (await page.locator(sel).boundingBox())!.width;
  const [tree0, palette0] = [await width("#sidebar"), await width("#palette")];

  const drag = async (sel: string, dx: number, dy = 0) => {
    const b = (await page.locator(sel).boundingBox())!;
    await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width / 2 + dx, b.y + b.height / 2 + dy, { steps: 5 });
    await page.mouse.up();
  };
  await drag('.splitter[data-panel="sidebar"]', 100);
  await drag('.splitter[data-panel="palette"]', -60);
  const inspector0 = (await page.locator("#inspector").boundingBox())!.height;
  await drag("#inspector-resize", 0, -80);
  expect(Math.round(await width("#sidebar"))).toBe(Math.round(tree0 + 100));
  expect(Math.round(await width("#palette"))).toBe(Math.round(palette0 + 60));
  expect(Math.round((await page.locator("#inspector").boundingBox())!.height)).toBe(Math.round(inspector0 + 80));
  await page.screenshot({ path: `${SCREENS}/17-resized-panels.png` });

  // Autosave (52) may open the model again after the reload.
  await page.reload();
  await expect(page.locator("#status")).toHaveText(/^(Ready\.|Restored basic\.archimate)$/);
  expect(Math.round(await width("#sidebar"))).toBe(Math.round(tree0 + 100));
  // Double-click restores the default.
  await page.locator('.splitter[data-panel="sidebar"]').dblclick();
  expect(Math.round(await width("#sidebar"))).toBe(Math.round(tree0));
});

test("right click anywhere in the app shows the main functions", async ({ page }) => {
  await loadSample(page);
  const menu = page.locator(".menu").first();
  const main = ["Undo", "Redo", "Find…", "Open…", "Save", "Import", "Export"];

  await page.locator("header").click({ button: "right", position: { x: 700, y: 20 } });
  for (const name of main) await expect(menu.getByRole("menuitem", { name: new RegExp(`^${name.replace("…", "…")}`) }).first()).toBeVisible();
  // Submenu flies out.
  await menu.getByRole("menuitem", { name: /^Export/ }).hover();
  await expect(page.locator('.menu[data-level="1"]')).toBeVisible();
  await page.keyboard.press("Escape");

  await page.locator('#palette .palette-item[data-kind="Goal"]').click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Place on View…" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: /^Save(?! As)/ })).toBeVisible();
  await menu.getByRole("menuitem", { name: "Place on View…" }).click();
  await expect(page.locator("#hint")).toContainText("Click on the view to place a Goal");
  await page.keyboard.press("Escape");

  await node(page, "Order").click();
  await page.locator("#inspector .insp-head").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Add Property" }).click();
  await expect(page.locator('#inspector [data-field="key-0"]')).toBeVisible();

  // The canvas menu ends with the main functions too.
  await node(page, "Order").click({ button: "right" });
  await expect(page.locator(".menu").getByRole("menuitem", { name: /^Import/ })).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/18-global-context-menu.png` });
});

test("hints: palette tooltip, Hints tab follows the selection and the palette (texts from Archi)", async ({ page }) => {
  await loadSample(page);
  await page.locator('#palette .palette-item[data-kind="BusinessActor"]').hover();
  const tip = page.locator(".hint-tooltip");
  await expect(tip).toContainText("A Business Actor represents a business entity that is capable of performing behavior.");
  await page.screenshot({ path: `${SCREENS}/19-hint-tooltip.png` });

  await page.click('#bottom-tabs [data-tab="hints"]');
  const hints = page.locator("#hints");
  await expect(hints.locator("h3")).toHaveText("Business Actor"); // last palette hover
  await node(page, "Place Order").click();
  await expect(hints.locator("h3")).toHaveText("Business Process");
  await expect(hints).toContainText("Examples:");
  await expect(hints.locator(".credit")).toContainText("MIT licence");
  await clickConnectionOf(page, "Customer");
  await expect(hints.locator("h3")).toHaveText(/Assignment relationship/i);
  await page.screenshot({ path: `${SCREENS}/19-hints-tab.png` });
});

test("the version from package.json shows in the header and in About Beam", async ({ page }) => {
  const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as { version: string };
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await expect(page.locator("#beam-version")).toHaveText(version);
  await page.locator("header").click({ button: "right", position: { x: 600, y: 10 } });
  await page.getByRole("menuitem", { name: "About Beam" }).click();
  await expect(page.locator("dialog.about h3")).toHaveText(`Beam ${version}`);
  await page.locator("dialog.about").getByRole("button", { name: "Close" }).click();
  await expect(page.locator("dialog.about")).toHaveCount(0);
});
