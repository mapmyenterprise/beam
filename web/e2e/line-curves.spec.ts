// Line curves and jumps (story 104) on the canvas, in Settings and in the SVG export. The drawn points
// are compared with Archi's in Node (web/unit/line-path.test.mjs); here: that the canvas draws them.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const FIXTURES = new URL("../../tests/fixtures/", import.meta.url);

const expected = readFileSync(new URL("expected/line-curves.txt", FIXTURES), "utf8")
  .trim()
  .split("\n")
  .map((l) => Object.fromEntries(l.split("|").map((f) => [f.slice(0, f.indexOf("=")), f.slice(f.indexOf("=") + 1)])));
const archi = (curves: boolean, jumps: boolean) =>
  expected
    .filter((r) => r.curves === String(curves) && r.jumps === String(jumps))
    .map((r) => r.drawn)
    .sort();

const drawn = async (page: Page) => (await page.locator("#canvas svg g.conn > polyline").evaluateAll((l) => l.map((e) => e.getAttribute("points")!))).sort();

test("connections are drawn with Archi's curves and jumps; Settings switches them off", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", {
    name: "line-curves.archimate",
    mimeType: "application/xml",
    buffer: readFileSync(new URL("line-curves.archimate", FIXTURES)),
  });
  await expect(page.locator("#canvas svg g.conn")).toHaveCount(43);
  expect(await drawn(page)).toEqual(archi(true, true));
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/104-line-curves.png` });

  // The export draws them too.
  await page.locator("#canvas svg").click({ button: "right", position: { x: 5, y: 300 } });
  await page.getByRole("menuitem", { name: "Export View as Image…" }).click();
  await page.selectOption("#image-format", "svg");
  const [download] = await Promise.all([page.waitForEvent("download"), page.locator("dialog button", { hasText: "Export" }).click()]);
  const svg = readFileSync(await download.path(), "utf8");
  for (const points of archi(true, true)) expect(svg).toContain(`points="${points}"`);

  await page.click("#settings");
  const dialog = page.locator("dialog.settings-dialog");
  await dialog.getByRole("button", { name: "Canvas" }).click();
  await dialog.getByLabel("Use line jumps for intersecting connections").uncheck();
  expect(await drawn(page)).toEqual(archi(true, false));
  await dialog.getByLabel("Use line jumps for intersecting connections").check();
  await dialog.getByLabel("Use line curves").uncheck();
  expect(await drawn(page)).toEqual(archi(false, true));

  // Remembered in this browser.
  await page.reload();
  await expect(page.locator("#canvas svg g.conn")).toHaveCount(43);
  expect(await drawn(page)).toEqual(archi(false, true));
});
