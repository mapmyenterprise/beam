// UI test for a view's connection router (story 90f). The routes are oracle-tested in Rust
// (crates/archimate-core/tests/manhattan_oracle.rs: Draw2d's points for 29 connections).
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

/** The routed points (the drawn line has curves and jumps, story 104) of every connection. */
async function polylines(page: Page): Promise<number[][][]> {
  return page.locator("svg .conn-hit").evaluateAll((lines) =>
    lines.map((l) =>
      (l.getAttribute("points") ?? "")
        .trim()
        .split(/\s+/)
        .map((p) => p.split(",").map(Number)),
    ),
  );
}

const orthogonal = (pts: number[][]) => pts.slice(1).every((p, i) => p[0] === pts[i][0] || p[1] === pts[i][1]);

test("Connection Router ▸ Manhattan draws every connection in right angles, one undo step, saved like Archi", async ({ page }) => {
  await loadSample(page);
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  const before = await polylines(page);
  expect(before.some((pts) => !orthogonal(pts))).toBe(true);

  await page.mouse.click(svg.x + 900, svg.y + 640, { button: "right" });
  const menu = page.locator(".menu");
  await menu.getByRole("menuitem", { name: "Connection Router" }).hover();
  await expect(menu.nth(1).getByRole("menuitemcheckbox", { name: "Manual" })).toHaveAttribute("aria-checked", "true");
  await menu.nth(1).getByRole("menuitemcheckbox", { name: "Manhattan" }).click();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Connection Router (Ctrl+Z)");
  const after = await polylines(page);
  expect(after.length).toBe(before.length);
  expect(after.every(orthogonal)).toBe(true);
  await page.screenshot({ path: `${SCREENS}/90f-manhattan.png` });

  // No bendpoint handles on a selected connection (Archi removes the bendpoint policy).
  await page.locator("svg .conn-hit").first().click({ force: true });
  await expect(page.locator("svg .conn-end")).toHaveCount(2);
  await expect(page.locator("svg .bend, svg .bend-new")).toHaveCount(0);

  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const xml = await (await import("node:fs/promises")).readFile(await download.path(), "utf8");
  expect(xml).toMatch(/name="Main View"[^>]*connectionRouterType="2"/);

  await page.keyboard.press("Control+z");
  expect(await polylines(page)).toEqual(before);
});
