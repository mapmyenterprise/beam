// A file is data: whatever it holds, opening it must not run code in the page.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

const BASIC = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/basic.archimate");

test("colours that are none are drawn as the default, not as markup", async ({ page }) => {
  const evil = "&quot;&gt;&lt;image href=&quot;x&quot; onerror=&quot;window.hacked=1&quot;/&gt;";
  const xml = (await fs.readFile(BASIC, "utf8"))
    .replace('name="Customer"', `name="${evil}"`)
    .replaceAll(/ (fill|line|font)Color="[^"]*"/g, "")
    .replaceAll(
      /<child xsi:type="archimate:DiagramObject"/g,
      `<child fillColor="${evil}" lineColor="${evil}" fontColor="${evil}" xsi:type="archimate:DiagramObject"`,
    )
    .replaceAll(/<sourceConnection /g, `<sourceConnection lineColor="${evil}" fontColor="${evil}" `);
  expect(xml.split("onerror").length).toBeGreaterThan(5);
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", { name: "evil.archimate", mimeType: "application/xml", buffer: Buffer.from(xml) });
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await expect(page.locator("#canvas g.node").first()).toBeVisible();
  await expect(page.locator("#canvas [onerror]")).toHaveCount(0);
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
});
