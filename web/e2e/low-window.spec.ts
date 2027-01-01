// Little room for the view (bug 219, GitHub #126): a low window or a tall panel at the bottom. The view ends where its
// area ends; nothing of it lies over the tabs below.
import { expect, test, type Page } from "./test";

const SCREENS = "test-results/screens";

/** What belongs to the bottom and is covered, or begins above the end of the area of the views. */
const covered = (page: Page) =>
  page.evaluate(() => {
    const end = document.getElementById("inspector-resize")!.getBoundingClientRect().top;
    const over = [...document.querySelectorAll<HTMLElement>("#canvas, #visualiser, .canvas-mirror")]
      .filter((el) => el.offsetParent !== null && el.getBoundingClientRect().bottom > end + 0.5)
      .map((el) => el.id || el.className);
    const tabs = [...document.querySelectorAll<HTMLElement>("#bottom-tabs button")]
      .filter((el) => {
        const r = el.getBoundingClientRect();
        const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return !hit || !el.contains(hit);
      })
      .map((el) => el.dataset.tab);
    return [...over, ...tabs];
  });

for (const height of [620, 480]) {
  test(`${height} pixels high, the panel as tall as it goes: the view stays in its area`, async ({ page }) => {
    await page.setViewportSize({ width: 1024, height });
    await page.goto("/");
    await page.click("#sample");
    await expect(page.locator("#status")).toContainText("Fixture Basic");
    await expect(page.locator("#canvas svg .node").first()).toBeVisible();
    expect(await covered(page)).toEqual([]);

    const bar = (await page.locator("#inspector-resize").boundingBox())!;
    await page.mouse.move(bar.x + 300, bar.y + 2);
    await page.mouse.down();
    await page.mouse.move(bar.x + 300, 10, { steps: 5 });
    await page.mouse.up();
    expect(await covered(page)).toEqual([]);
    // Some of the view is left, and the panel ends with the window.
    expect(await page.locator("#canvas").evaluate((el) => el.getBoundingClientRect().height)).toBeGreaterThan(60);
    expect(await page.locator("#inspector").evaluate((el) => window.innerHeight - el.getBoundingClientRect().bottom)).toBeGreaterThanOrEqual(-0.5);
    await page.screenshot({ path: `${SCREENS}/219-low-window-${height}.png` });

    for (const tab of ["scripts", "hints", "analysis", "query", "history", "compare", "releases", "validator"]) {
      await page.click(`#bottom-tabs [data-tab="${tab}"]`);
      expect(await covered(page), tab).toEqual([]);
    }
  });
}
