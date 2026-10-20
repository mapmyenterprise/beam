// Validator tab: Archi's model Validator. Rules and texts: crates/archimate-core/tests/validator.rs
// (and the Archi oracle in tests/fixtures/expected/validator-*.txt when present).
import { expect, test } from "@playwright/test";

const SCREENS = "test-results/screens";

test("validate the sample model, read an explanation, reveal the object", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await page.locator("header").click({ button: "right", position: { x: 640, y: 10 } });
  await page.getByRole("menuitem", { name: "Validate Model" }).click();
  const v = page.locator("#validator");
  await expect(v).toBeVisible();
  await expect(v.locator(".val-category")).toHaveText(["Warnings (4 items)", "Advice (1 item)"]);
  await expect(v.locator(".val-issue").first()).toContainText("'Order Record' is not used in a View");

  // The nesting advice: explanation, then reveal the figure on its view.
  const advice = v.locator(".val-issue.advice").first();
  await expect(advice).toContainText("'Shop App' is nested inside of 'App Server'");
  await advice.click();
  await expect(v.locator(".val-explain")).toContainText("this is only visual");
  await page.screenshot({ path: `${SCREENS}/70-validator.png` });
  await v.getByRole("button", { name: "Reveal Object" }).click();
  await expect(page.locator("#canvas .selection")).toHaveCount(1);
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Shop App");
});

test("an empty new model is OK", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#new-model");
  await page.locator('#bottom-tabs [data-tab="validator"]').click();
  await page.locator('#validator [data-action="validate"]').click();
  await expect(page.locator("#validator .val-ok")).toContainText("Everything is OK");
});
