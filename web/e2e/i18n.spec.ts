// UI language (backlog 29): English source, German translation, picker. Every text passed through
// t() and every static text of index.html must have a German entry (tools/i18n-check.mjs).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
// @ts-expect-error plain ES module without types
import { codeKeys, staticKeys } from "../tools/i18n-check.mjs";

const SCREENS = "test-results/screens";
const WEB = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

test("de.json translates every UI text", () => {
  const de = JSON.parse(fs.readFileSync(path.join(WEB, "src/i18n/de.json"), "utf8")) as Record<string, string>;
  const missing = [...new Set<string>([...codeKeys(), ...staticKeys()])].filter((k) => !(k in de));
  expect(missing).toEqual([]);
  // Placeholders survive the translation.
  for (const [en, text] of Object.entries(de)) {
    const names = (s: string) =>
      [...s.matchAll(/\{(\w+)\}/g)]
        .map((m) => m[1])
        .sort()
        .join(",");
    expect(names(text), en).toBe(names(en));
  }
});

test("German UI: static page, menus with German key names, status line; switch back to English", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("beam.lang", "de"));
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Bereit.");
  await expect(page.locator("#sample")).toHaveText("Beispiel laden");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 Elemente, 9 Beziehungen, 2 Views");
  await page.locator("header").click({ button: "right", position: { x: 640, y: 10 } });
  const undo = page.getByRole("menuitem", { name: /^Rückgängig/ });
  await expect(undo).toBeVisible();
  await expect(undo.locator("kbd")).toHaveText("Strg+Z");
  await page.screenshot({ path: `${SCREENS}/72-german-ui.png` });
  await page.keyboard.press("Escape");

  // The picker switches the language (the page reloads).
  await page.addInitScript(() => localStorage.removeItem("beam.lang"));
  await page.locator("#language").selectOption("en");
  // The switch reloads the page; autosave (52) may open the sample again.
  await expect(page.locator("#status")).toHaveText(/^(Ready\.|Restored basic\.archimate)$/);
  await expect(page.locator("#sample")).toHaveText("Load sample");
});
