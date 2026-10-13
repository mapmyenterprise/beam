// Visual comparison with real Archi: opens tests/fixtures/notation.archimate and screenshots each
// view to test-results/screens/notation-<view>.png. Archi's own renderings of the same views are in
// tests/fixtures/notation/<view>.png (from tests/build-fixture-notation.ajs). Compare them side by side.
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

// Archi rendered the references at this machine's 150 % display scale; match it for like-for-like images.
test.use({ deviceScaleFactor: 1.5, viewport: { width: 1400, height: 1800 } });

const FIXTURE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/notation.archimate");
const VIEWS: [string, string][] = [
  ["Elements type 0", "elements-type0"],
  ["Elements type 1", "elements-type1"],
  ["Relationships", "relationships"],
  ["Misc", "misc"],
];

for (const [title, file] of VIEWS) {
  test(`notation: ${title}`, async ({ page }) => {
    await page.goto("/");
    await expect(page.locator("#status")).toHaveText("Ready.");
    await page.setInputFiles("#file", FIXTURE);
    await expect(page.locator("#status")).toContainText("Fixture Notation");
    await page.locator("#tree .item.view", { hasText: new RegExp(`^${title}$`) }).click();
    await expect(page.locator("#tree .item.view.active")).toHaveText(title);
    await page.locator("#canvas svg").screenshot({ path: `test-results/screens/notation-${file}${process.env.SCREEN_TAG ?? ""}.png` });
  });
}
