// Archi model templates in the UI: "New Model from Template…" (here with the template Archi itself
// ships) and "Save As Template…" round trip. Format rules: crates/archimate-core/tests/template.rs.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const ARCHI_TEMPLATE = path.join(ROOT, "tests/fixtures/templates/customizable-report.architemplate");

async function common(page: Page, item: string) {
  await page.locator("header").click({ button: "right", position: { x: 640, y: 10 } });
  await page.getByRole("menuitem", { name: item }).click();
}

async function fromTemplate(page: Page, file: string) {
  const chooser = page.waitForEvent("filechooser");
  await common(page, "New Model from Template…");
  await (await chooser).setFiles(file);
  await expect(page.locator("dialog.template")).toBeVisible();
}

test("new model from Archi's own template", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await fromTemplate(page, ARCHI_TEMPLATE);
  await expect(page.locator("dialog.template .tpl-name")).toHaveText("Customizable Report (with tag support)");
  await expect(page.locator("dialog.template img.tpl-thumb")).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/69-template-new.png` });
  await page.locator("dialog.template").getByRole("button", { name: "Create" }).click();
  await expect(page.locator("#status")).toContainText("(new) ");
  await expect(page.locator("#tree .item.view").first()).toBeVisible();
});

test("save as template, then create a model from it", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
  await common(page, "Save As Template…");
  await page.locator('dialog.template [data-field="tpl-name"]').fill("Beam Test Template");
  await page.locator('dialog.template [data-field="tpl-description"]').fill("Two views\nand the basics");
  const download = page.waitForEvent("download");
  await page.locator("dialog.template").getByRole("button", { name: "Save" }).click();
  const d = await download;
  expect(d.suggestedFilename()).toBe("Beam Test Template.architemplate");
  const file = (await d.path())!;
  const zip = fs.readFileSync(file).toString("latin1");
  // Archi's entries: manifest, one thumbnail per view (key first), the model.
  for (const entry of ["manifest.xml", "Thumbnails/1.png", "Thumbnails/2.png", "model.archimate"]) expect(zip).toContain(entry);

  await fromTemplate(page, file);
  await expect(page.locator("dialog.template .tpl-name")).toHaveText("Beam Test Template");
  await expect(page.locator("dialog.template .tpl-description")).toHaveText("Two views\nand the basics");
  await page.locator("dialog.template").getByRole("button", { name: "Create" }).click();
  await expect(page.locator("#status")).toContainText("(new) Fixture Basic — 13 elements, 9 relationships, 2 views");
});
