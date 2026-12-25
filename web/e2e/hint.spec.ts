// The hint line (bug 193): what a tool waits for and why something is refused can be read as a whole at every
// width, for as long as it matters, and the view does not move for it.
import { expectWholeHint } from "./hint-line";
import { expect, test, type Page } from "./test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page, lang = "en") {
  await page.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText(lang === "de" ? "Bereit." : "Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic");
}

const node = (page: Page, name: string) => page.locator(`svg g.node[data-name="${name}"]`);
const place = (page: Page) => page.locator("#canvas").evaluate((el) => JSON.stringify(el.getBoundingClientRect()));

const TEXTS = {
  en: [
    "Click a figure or connection to copy its format",
    "Archi does not copy the format of junctions and images",
    "Click figures or connections to paste the format (double-click empty canvas to clear, Esc to stop)",
  ],
  de: [
    "Eine Figur oder Verbindung anklicken, um ihr Format aufzunehmen",
    "Archi überträgt das Format von Junctions und Bildern nicht",
    "Figuren oder Verbindungen anklicken, um das Format zu übertragen (Doppelklick auf eine leere Stelle leert, Esc beendet)",
  ],
};

for (const lang of ["en", "de"] as const)
  for (const width of [1400, 1024, 700]) {
    test(`what a tool waits for and why it refuses is there as a whole (${lang}, ${width} pixels)`, async ({ page }) => {
      const [first, refusal, primed] = TEXTS[lang];
      await page.setViewportSize({ width, height: 800 });
      await loadSample(page, lang);
      // In the page before there is a text, so that a screen reader hears it.
      await expect(page.locator("#hint")).toHaveAttribute("role", "status");
      await expect(page.locator("#hint")).toHaveText("");
      const before = await place(page);
      await page.click("#tool-format");
      await expectWholeHint(page, first);

      const junction = page.locator('svg g.node[data-name=""]').first();
      await junction.scrollIntoViewIfNeeded();
      await junction.click();
      await expectWholeHint(page, refusal);
      await page.screenshot({ path: `${SCREENS}/193-refused-${lang}-${width}.png` });

      // The next thing the user does ends the message, and the tool says again what it waits for.
      await page.keyboard.press("Shift");
      await expect(page.locator("#hint")).toHaveText(refusal);
      await page.keyboard.press("ArrowUp");
      await expect(page.locator("#hint")).toHaveText(first);
      await node(page, "Place Order").click();
      await expectWholeHint(page, primed);
      await page.screenshot({ path: `${SCREENS}/193-hint-${lang}-${width}.png` });

      await page.keyboard.press("Escape");
      await expect(page.locator("#hint")).toHaveText("");
      expect(await place(page)).toBe(before);
    });
  }

test("a message about what comes next stays until then", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item", { hasText: "Buyer" }).first().click();
  await page.keyboard.press("Control+x");
  await expectWholeHint(page, "Cut 1 – select a folder and paste (Ctrl+V)");
  await page.locator("#tree summary", { hasText: "Business" }).click();
  await expectWholeHint(page, "Cut 1 – select a folder and paste (Ctrl+V)");
  await page.click("#tool-connect");
  await expectWholeHint(page, "Click the source element");
});
