// A damaged file in which an id is there twice or missing (story 159): Beam repairs it when it is opened
// or imported, says what it changed, and everything works on.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";
import { importNow } from "./import-helpers";

const SCREENS = "test-results/screens";
const BASIC = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/basic.archimate");
const CUSTOMER = "id-50a15649314e4be7a303cc1c540020ab";

/** The buyer has the customer's id, the note none. */
const damaged = async () => {
  const xml = (await fs.readFile(BASIC, "utf8"))
    .replace(' id="id-0989a2ff30a24f36b98df5525dcd3111"', ` id="${CUSTOMER}"`)
    .replace(' id="id-3e2289c0c7f94da0aa217c0ed9e597bf"', "");
  return { name: "damaged.archimate", mimeType: "application/xml", buffer: Buffer.from(xml) };
};

async function start(page: Page, ready: string, lang?: string) {
  if (lang) await page.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText(ready);
}

test("a damaged file says what was repaired and can be edited", async ({ page }) => {
  const failures: string[] = [];
  page.on("pageerror", (e) => failures.push(e.message));
  await start(page, "Ready.");
  await page.setInputFiles("#file", await damaged());
  const told = page.locator("dialog.repaired");
  await expect(told).toContainText("Damaged File Repaired");
  await expect(told.locator("li")).toHaveText([/^Business Actor “Customer” had the id of another object$/, /^Note in the view “Main View”, had no id$/]);
  await page.screenshot({ path: `${SCREENS}/159-repaired.png` });
  await told.getByRole("button", { name: "OK" }).click();
  await expect(told).toHaveCount(0);

  const tree = page.locator("#tree .item", { hasText: /^Customer$/ });
  await tree.click();
  await page.keyboard.press("Delete");
  await page.getByRole("dialog").getByRole("button", { name: "Yes" }).click();
  await expect(tree).toHaveCount(0);
  await page.keyboard.press("Control+z");
  await expect(tree).toHaveCount(1);
  expect(failures).toEqual([]);

  // The working copy after a reload has the new ids already.
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "2");
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored damaged.archimate");
  await expect(page.locator("#canvas g.node").first()).toBeVisible();
  await expect(told).toHaveCount(0);
});

test("a damaged file that is imported says so, too", async ({ page }) => {
  await start(page, "Ready.");
  await page.click("#new-model");
  await importNow(page, "Model into this Model (merge)…", await damaged());
  const told = page.locator("dialog.repaired");
  await expect(told).toContainText("The file itself stays as it is.");
  await told.getByRole("button", { name: "OK" }).click();
  await expect(page.locator("#tree .item", { hasText: /^Customer$/ })).toHaveCount(1);
});

test("the same in German", async ({ page }) => {
  await start(page, "Bereit.", "de");
  await page.setInputFiles("#file", await damaged());
  const told = page.locator("dialog.repaired");
  await expect(told).toContainText("Beschädigte Datei repariert");
  await expect(told.locator("li").first()).toContainText("„Customer“ hatte die ID eines anderen Objekts");
  await page.screenshot({ path: `${SCREENS}/159-repaired-de.png` });
});
