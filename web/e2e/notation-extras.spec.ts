// Notation details against real Archi: opens tests/fixtures/notation-extras.archimate (built by
// tests/build-fixture-notation-extras.ajs) and screenshots each view to
// test-results/screens/notation-extras-<view>.png. Archi's own renderings of the same views are
// tests/fixtures/notation/extras-<view>.png: compare them side by side. The checks below read the
// SVG the canvas draws (backlog 95, 96, 100, 101, 106, 125).
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const FIXTURE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/notation-extras.archimate");
const VIEWS: [string, string][] = [
  ["Junctions", "junctions"],
  ["Borders", "borders"],
  ["Line colours", "line-colours"],
  ["Legend", "legend"],
];

async function openView(page: Page, title: string) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", FIXTURE);
  await expect(page.locator("#status")).toContainText("Fixture Notation Extras");
  await page.locator("#tree .item.view", { hasText: new RegExp(`^${title}$`) }).click();
  await expect(page.locator("#tree .item.view.active")).toHaveText(title);
}

const node = (page: Page, name: string) => page.locator(`#canvas g.node[data-name="${name}"]`).first();

/** Screen centre of a figure (from its data-bounds and the SVG's zoom). */
async function centre(page: Page, name: string) {
  const [x, y, w, h] = (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);
  const svg = page.locator("#canvas svg");
  const r = (await svg.boundingBox())!;
  const z = await svg.evaluate((s) => Number(s.getAttribute("width")) / Number(s.getAttribute("viewBox")!.split(" ")[2]));
  return { x: r.x + (x + w / 2) * z, y: r.y + (y + h / 2) * z };
}

test.describe("screens at Archi's 150 %", () => {
  // Archi rendered the references at this machine's 150 % display scale; match it for like-for-like images.
  test.use({ deviceScaleFactor: 1.5, viewport: { width: 1400, height: 1800 } });
  for (const [title, file] of VIEWS) {
    test(`notation extras: ${title}`, async ({ page }) => {
      await openView(page, title);
      await page.locator("#canvas svg").screenshot({ path: `test-results/screens/notation-extras-${file}${process.env.SCREEN_TAG ?? ""}.png` });
    });
  }
});

test("an Or junction is an outline in the line colour, an And junction is filled (96)", async ({ page }) => {
  await openView(page, "Junctions");
  const and = node(page, "And 15").locator("ellipse");
  await expect(and).toHaveClass("junction-and");
  await expect(and).toHaveAttribute("fill", "#000000");
  // Or: no fill, the line colour derived from the (black) fill.
  const or = node(page, "Or 15").locator("ellipse");
  await expect(or).toHaveClass("junction-or");
  await expect(or).toHaveAttribute("fill", "none");
  await expect(or).toHaveAttribute("stroke", "#000000");
  // 15 px: the 1-px outline stays inside the bounds (radius (15 - 1) / 2).
  await expect(or).toHaveAttribute("rx", "7");
  // A red fill: And filled red; Or outlined in the derived line colour (red × 0.7).
  await expect(node(page, "And red").locator("ellipse")).toHaveAttribute("fill", "#ff0000");
  await expect(node(page, "Or red").locator("ellipse")).toHaveAttribute("stroke", "#b20000");
  await expect(node(page, "Or red").locator("ellipse")).toHaveAttribute("fill", "none");

  // The SVG export draws the same outline.
  await page.click("#export-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
  const dlg = page.locator("dialog.image-export-dialog");
  await dlg.locator("#image-format").selectOption("svg");
  const [svg] = await Promise.all([page.waitForEvent("download"), dlg.getByRole("button", { name: "Export" }).click()]);
  const text = await fs.readFile(await svg.path(), "utf8");
  expect(text.match(/class="junction-or"[^>]*fill="none"/g)?.length).toBe(7);
  expect(text.match(/class="junction-and"/g)?.length).toBe(3);

  // And the PNG export (looked at in the screens folder).
  await page.click("#export-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
  await dlg.locator("#image-format").selectOption("png");
  const [png] = await Promise.all([page.waitForEvent("download"), dlg.getByRole("button", { name: "Export" }).click()]);
  await fs.mkdir("test-results/screens", { recursive: true });
  await fs.copyFile(await png.path(), "test-results/screens/notation-extras-junctions-export.png");
});

test("a junction has no resize handles but still moves (125)", async ({ page }) => {
  await openView(page, "Junctions");
  const before = await node(page, "Or 30").getAttribute("data-bounds");
  const c = await centre(page, "Or 30");
  await page.mouse.click(c.x, c.y);
  await expect(page.locator("#canvas rect.selection")).toHaveCount(1);
  await expect(page.locator("#canvas rect.handle")).toHaveCount(0);
  // Another figure does get the eight handles.
  const s = await centre(page, "Start");
  await page.mouse.click(s.x, s.y);
  await expect(page.locator("#canvas rect.handle")).toHaveCount(8);

  // Drag the junction by 40 px: it moves, its size stays 30 x 30.
  await page.mouse.move(c.x, c.y);
  await page.mouse.down();
  await page.mouse.move(c.x + 20, c.y + 10, { steps: 4 });
  await page.mouse.move(c.x + 40, c.y + 20, { steps: 4 });
  await page.mouse.up();
  const [x0, y0] = before!.split(" ").map(Number);
  const [x1, y1, w1, h1] = (await node(page, "Or 30").getAttribute("data-bounds"))!.split(" ").map(Number);
  expect(x1).toBeGreaterThan(x0 + 20);
  expect(y1).toBeGreaterThan(y0 + 5);
  expect([w1, h1]).toEqual([30, 30]);
});
