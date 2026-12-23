// Narrow windows (bug 150): at 1024 pixels every control of the header and the view toolbar can be
// reached, in both languages, with and without a server.
import { expect, test, type Page } from "@playwright/test";
import { ANNA, MockServer, presence } from "./collab-mock";

const SCREENS = "test-results/screens";

test.use({ viewport: { width: 1024, height: 800 } });

/** The shown controls whose middle is not theirs to click: outside the window or covered. */
const unreachable = (page: Page) =>
  page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("header button, header .button, header select, #view-toolbar button")]
      .filter((el) => el.offsetParent !== null)
      .filter((el) => {
        const r = el.getBoundingClientRect();
        const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return r.left < 0 || r.right > window.innerWidth || !hit || !el.contains(hit);
      })
      .map((el) => el.id || el.textContent),
  );

const headerHeight = (page: Page) => page.locator("header").evaluate((el) => el.getBoundingClientRect().height);

for (const lang of ["en", "de"]) {
  test(`${lang}, without a server: header and toolbar are reachable`, async ({ page }) => {
    await page.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
    await page.goto("/");
    await expect(page.locator("#status")).toHaveText(lang === "de" ? "Bereit." : "Ready.");
    await page.click("#sample");
    await expect(page.locator("#status")).toContainText("Fixture Basic");
    await expect(page.locator("#autosave")).not.toHaveText("");
    expect(await unreachable(page)).toEqual([]);
    await page.screenshot({ path: `${SCREENS}/150-narrow-${lang}.png` });

    // A long message shortens; it does not add a row.
    const before = await headerHeight(page);
    await page.locator("#status").evaluate((el) => (el.textContent = "A long message ".repeat(20)));
    expect(await headerHeight(page)).toBe(before);
    expect(await page.locator("#status").evaluate((el) => el.getBoundingClientRect().width)).toBeGreaterThanOrEqual(150);

    await page.click("#settings");
    await expect(page.locator("dialog.settings-dialog")).toBeVisible();
  });

  test(`${lang}, in a shared model: account, language and settings are reachable`, async ({ page }) => {
    await page.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
    const server = new MockServer(page, { peers: [{ peer: ANNA, presence: presence({}) }] });
    await server.install();
    await page.goto(`/m/${server.o.model}`);
    await expect(page.locator("#status")).toContainText("Fixture Basic");
    await expect(page.locator("#avatars .avatar")).toHaveCount(2);
    expect(await unreachable(page)).toEqual([]);
    await page.screenshot({ path: `${SCREENS}/150-narrow-shared-${lang}.png` });

    await page.click("#account-menu");
    await expect(page.locator('.menu [role="menuitem"]').first()).toBeVisible();
    await page.keyboard.press("Escape");

    // Offline, with "Retry now" in the header too.
    await server.drop();
    await expect(page.locator("#sync-status .retry")).toBeVisible();
    expect(await unreachable(page)).toEqual([]);
  });
}
