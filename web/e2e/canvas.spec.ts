// Zoom, pan, grid and snapping on the canvas, as Archi does them (GEF/Draw2d sources in
// sources/gef, knowledge/archi-internals/canvas.md). The snapping maths is unit-tested in
// crates/archimate-core/src/snap.rs; these tests check that the canvas uses it.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`#canvas g.node[data-name="${name}"]`).first();

/** Absolute model bounds of a figure (its data-bounds). */
async function bounds(page: Page, name: string) {
  const [x, y, width, height] = (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);
  return { x, y, width, height };
}

/** Current zoom: SVG pixel width over its viewBox width. */
async function zoomOf(page: Page) {
  return page.locator("#canvas svg").evaluate((s) => Number(s.getAttribute("width")) / Number(s.getAttribute("viewBox")!.split(" ")[2]));
}

/** Screen position of a model point. */
async function screen(page: Page, p: { x: number; y: number }) {
  const r = (await page.locator("#canvas svg").boundingBox())!;
  const z = await zoomOf(page);
  return { x: r.x + p.x * z, y: r.y + p.y * z };
}

async function centre(page: Page, name: string) {
  const b = await bounds(page, name);
  return screen(page, { x: b.x + b.width / 2, y: b.y + b.height / 2 });
}

/** Drag by a screen offset in small steps (GEF needs moves past its threshold). */
async function dragBy(
  page: Page,
  from: { x: number; y: number },
  dx: number,
  dy: number,
  opts: { button?: "left" | "middle"; hold?: () => Promise<void> } = {},
) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down({ button: opts.button ?? "left" });
  await page.mouse.move(from.x + dx / 2, from.y + dy / 2, { steps: 4 });
  await page.mouse.move(from.x + dx, from.y + dy, { steps: 4 });
  await opts.hold?.();
  await page.mouse.up({ button: opts.button ?? "left" });
}

async function gridMenu(page: Page, item: string) {
  await page.click("#grid-menu");
  await page.getByRole("menuitemcheckbox", { name: item }).click();
}

test("snap to grid when moving and resizing; Alt moves freely", async ({ page }) => {
  await loadSample(page);
  // Customer at 40,40 (not on the 12 px grid). Raw target 93,81 -> nearest grid point 96,84.
  await dragBy(page, await centre(page, "Customer"), 53, 41);
  expect(await bounds(page, "Customer")).toMatchObject({ x: 96, y: 84, width: 120, height: 55 });
  // Guides beat the grid: a top edge 3 px from the Junction's bottom edge (74) snaps onto it.
  await page.keyboard.press("Control+z");
  await dragBy(page, await centre(page, "Customer"), 53, 31);
  expect(await bounds(page, "Customer")).toMatchObject({ x: 96, y: 74 });
  await page.keyboard.press("Control+z");
  await dragBy(page, await centre(page, "Customer"), 53, 41);

  // Bottom-right handle: the last pixel column/row lands on a grid line (GEF: x + width - 1).
  const b = await bounds(page, "Customer");
  const handle = await screen(page, { x: b.x + b.width, y: b.y + b.height });
  await dragBy(page, handle, 17, 9);
  const r = await bounds(page, "Customer");
  expect((r.x + r.width - 1) % 12).toBe(0);
  expect((r.y + r.height - 1) % 12).toBe(0);
  expect(r).toMatchObject({ x: 96, y: 84, width: 133, height: 61 });

  // Alt held: no snapping (GEF MODIFIER_NO_SNAPPING on Windows/Linux).
  await page.keyboard.down("Alt");
  await dragBy(page, await centre(page, "Customer"), 7, 5);
  await page.keyboard.up("Alt");
  expect(await bounds(page, "Customer")).toMatchObject({ x: 103, y: 89 });
});

test("alignment guides: a dragged figure snaps to a sibling and a blue guide shows", async ({ page }) => {
  await loadSample(page);
  await gridMenu(page, "Snap to Grid"); // only the guides
  // Order (440,180) dragged 203 px right: its centre comes within 3 px of Order Service's centre.
  await dragBy(page, await centre(page, "Order"), 203, 60, {
    hold: async () => {
      await expect(page.locator("#canvas line.guide")).toHaveCount(1);
      await page.screenshot({ path: `${SCREENS}/65-alignment-guide.png` });
    },
  });
  expect(await bounds(page, "Order")).toMatchObject({ x: 640, y: 240 });
  await expect(page.locator("#canvas line.guide")).toHaveCount(0);

  // All snapping off: exact.
  await gridMenu(page, "Snap to Alignment Guides");
  await gridMenu(page, "Snap to Equal Spacing");
  // Grab it left of the centre: the Order Service -> Place Order line now runs through the middle.
  const grip = await centre(page, "Order");
  await dragBy(page, { x: grip.x - 30, y: grip.y }, 3, 7);
  expect(await bounds(page, "Order")).toMatchObject({ x: 643, y: 247 });
});

test("zoom: buttons, keys, Ctrl+wheel around the pointer, fit; editing works at any zoom", async ({ page }) => {
  await loadSample(page);
  await expect(page.locator("#zoom-level")).toHaveText("100%");
  await page.click("#zoom-in");
  await expect(page.locator("#zoom-level")).toHaveText("150%");
  expect(await zoomOf(page)).toBeCloseTo(1.5);
  await page.keyboard.press("Control+0");
  await expect(page.locator("#zoom-level")).toHaveText("100%");
  await page.keyboard.press("Control+-");
  await expect(page.locator("#zoom-level")).toHaveText("75%");
  await page.keyboard.press("Control+=");
  await expect(page.locator("#zoom-level")).toHaveText("100%");

  // Ctrl+wheel keeps the point under the pointer in place.
  // Zooming around the canvas centre scrolled the view; start from the top-left again.
  await page.locator("#canvas").evaluate((c) => c.scrollTo(0, 0));
  const before = await centre(page, "Buyer");
  await page.mouse.move(before.x, before.y);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -100);
  await page.keyboard.up("Control");
  await expect(page.locator("#zoom-level")).toHaveText("150%");
  await page.mouse.wheel(0, 0);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -100);
  await page.keyboard.up("Control");
  await expect(page.locator("#zoom-level")).toHaveText("200%");
  const after = await centre(page, "Buyer");
  expect(Math.abs(after.x - before.x)).toBeLessThan(2);
  expect(Math.abs(after.y - before.y)).toBeLessThan(2);
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/63-zoom-200.png` });

  // At 200 %: clicking selects the figure under the pointer, a drag moves by half the screen distance.
  await page.mouse.click(after.x, after.y);
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Buyer");
  await page.waitForTimeout(450); // a press right after the click would be a double click (rename)
  await page.keyboard.down("Alt");
  await dragBy(page, after, 100, 40);
  await page.keyboard.up("Alt");
  expect(await bounds(page, "Buyer")).toMatchObject({ x: 290, y: 60 });

  // Fit page: the whole drawing is visible.
  await page.click("#zoom-level");
  await page.getByRole("menuitem", { name: "Fit Page" }).click();
  const canvasBox = (await page.locator("#canvas").boundingBox())!;
  for (const name of ["Order Service", "App Server", "Buyer"]) {
    const b = await bounds(page, name);
    const far = await screen(page, { x: b.x + b.width, y: b.y + b.height });
    expect(far.x).toBeLessThanOrEqual(canvasBox.x + canvasBox.width + 1);
    expect(far.y).toBeLessThanOrEqual(canvasBox.y + canvasBox.height + 1);
  }
  const fitted = await page.locator("#zoom-level").textContent();

  // Zoom is kept per view.
  await page.locator("#tree .item", { hasText: /^Second View$/ }).click();
  await expect(page.locator("#zoom-level")).toHaveText("100%");
  await page.locator("#tree .item", { hasText: /^Main View$/ }).click();
  await expect(page.locator("#zoom-level")).toHaveText(fitted!);
});

test("grid: shown on request, remembered across reloads", async ({ page }) => {
  await loadSample(page);
  await expect(page.locator("#canvas g.grid")).toHaveCount(0);
  await gridMenu(page, "Show Grid");
  await expect(page.locator("#canvas g.grid")).toHaveCount(1);
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/64-grid.png` });
  // Below 70 % only the major lines are drawn (HierarchicalGridLayer).
  await page.keyboard.press("Control+-");
  await page.keyboard.press("Control+-");
  await expect(page.locator("#canvas #grid-minor")).toHaveCount(0);
  await expect(page.locator("#canvas #grid-major")).toHaveCount(1);

  // The reload opens the model again (backlog 52) with the grid as it was.
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
  await expect(page.locator("#canvas g.grid")).toHaveCount(1);
  await page.click("#grid-menu");
  await expect(page.getByRole("menuitemcheckbox", { name: "Show Grid" })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("menuitemcheckbox", { name: "Snap to Grid" })).toHaveAttribute("aria-checked", "true");
});

test("pan with the middle mouse button and with Space held", async ({ page }) => {
  await loadSample(page);
  await page.keyboard.press("Control+=");
  await page.keyboard.press("Control+=");
  await page.keyboard.press("Control+=");
  await expect(page.locator("#zoom-level")).toHaveText("300%");
  const canvas = page.locator("#canvas");
  await canvas.evaluate((c) => c.scrollTo(200, 200));
  const box = (await canvas.boundingBox())!;
  const mid = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const scroll = () => canvas.evaluate((c) => ({ left: c.scrollLeft, top: c.scrollTop }));

  await dragBy(page, mid, -120, -60, { button: "middle" });
  expect(await scroll()).toEqual({ left: 320, top: 260 });

  await page.keyboard.down("Space");
  await dragBy(page, mid, 100, 50);
  await page.keyboard.up("Space");
  expect(await scroll()).toEqual({ left: 220, top: 210 });
  // Panning selects and moves nothing.
  await expect(page.locator("#canvas .selection")).toHaveCount(0);

  // A button clicked before keeps the focus, but Space over the canvas still pans and does not press it.
  await page.click("#zoom-in");
  await expect(page.locator("#zoom-level")).toHaveText("400%");
  const before = await scroll();
  await page.mouse.move(mid.x, mid.y);
  await page.keyboard.down("Space");
  await dragBy(page, mid, 60, 30);
  await page.keyboard.up("Space");
  expect(await scroll()).toEqual({ left: before.left - 60, top: before.top - 30 });
  await expect(page.locator("#zoom-level")).toHaveText("400%");
});

test("Space presses a button reached with the keyboard", async ({ page }) => {
  await loadSample(page);
  await page.locator("#zoom-out").focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  const zoom = await page.locator("#zoom-level").textContent();
  await page.keyboard.press("Space");
  await expect(page.locator("#zoom-level")).not.toHaveText(zoom!);
  await expect(page.locator("#canvas")).not.toHaveClass(/pan-ready/);
});

test("equal spacing (beyond Archi): a figure snaps to equal gaps and shows measured markers", async ({ page }) => {
  await loadSample(page);
  await gridMenu(page, "Snap to Grid");
  await gridMenu(page, "Snap to Alignment Guides");
  // Buyer sits exactly between Customer (ends at 160) and Place Order (starts at 440): 80 px each side.
  await dragBy(page, await centre(page, "Buyer"), 3, 2, {
    hold: async () => {
      await expect(page.locator("#canvas g.gap")).toHaveCount(2);
      await expect(page.locator("#canvas g.gap text").first()).toHaveText("80");
      await page.locator("#canvas").screenshot({ path: `${SCREENS}/67-equal-spacing.png` });
    },
  });
  expect(await bounds(page, "Buyer")).toMatchObject({ x: 240, y: 42 });
  await expect(page.locator("#canvas g.gap")).toHaveCount(0);

  await gridMenu(page, "Snap to Equal Spacing");
  await page.waitForTimeout(450);
  await dragBy(page, await centre(page, "Buyer"), 3, 0);
  expect((await bounds(page, "Buyer")).x).toBe(243);
});
