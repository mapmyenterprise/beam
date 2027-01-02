// View references (story 108): drawn with Archi's icons, a double-click opens the view, a rename names the view.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "./test";

const SCREENS = "test-results/screens";
const FIXTURE = new URL("../../tests/fixtures/view-references.archimate", import.meta.url);

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);

async function open(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", { name: "view-references.archimate", mimeType: "application/xml", buffer: readFileSync(FIXTURE) });
  await page.locator("#tree .item.view", { hasText: "Overview" }).click();
  await expect(page.locator("#canvas svg g.node")).toHaveCount(8);
}

/** The middle of the lower edge area: off the text and the icon. */
const OFF_TEXT = { x: 30, y: 45 };

test("references show Archi's icon for the kind of view", async ({ page }) => {
  await open(page);
  await expect(node(page, "Detail View")).toHaveCount(3);
  // Two squares and the little one for an ArchiMate view, two notes for a sketch, the grid of a canvas.
  await expect(node(page, "Detail View").first().locator('rect[stroke="#1469ab"]')).toHaveCount(3);
  await expect(node(page, "A Sketch").first().locator('rect[stroke="#404040"]')).toHaveCount(2);
  await expect(node(page, "A Canvas").first().locator('rect[fill="#c8e6f7"]')).toHaveCount(2);
  // 18 px and the line width from the right, 6 px from the top (20 20 120 55; 20 100 160 70 with width 3).
  const icon = (i: number) => node(page, "Detail View").nth(i).locator('rect[stroke="#1469ab"]').first();
  await expect(icon(0)).toHaveAttribute("x", "121.5");
  await expect(icon(0)).toHaveAttribute("y", "26.5");
  await expect(icon(1)).toHaveAttribute("x", "159.5");
  // Left-aligned text does not make room for the icon: one line in a figure 70 px wide.
  await expect(node(page, "Detail View").nth(2).locator("text")).toHaveCount(1);
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/108-view-references.png` });
});

test("the inspector shows the referenced view; a rename names the view everywhere", async ({ page }) => {
  await open(page);
  await node(page, "Detail View").first().click({ position: OFF_TEXT });
  const insp = page.locator("#inspector");
  await expect(insp.locator("textarea").first()).toHaveValue("What the detail view shows");
  await expect(insp.locator(".insp-appear")).toBeVisible();

  await page.keyboard.press("F2");
  await expect(page.locator(".inline-edit")).toBeFocused();
  await page.keyboard.type("Customer Details");
  await page.keyboard.press("Enter");
  await expect(node(page, "Customer Details")).toHaveCount(3);
  await expect(page.locator("#tree .item.view", { hasText: "Customer Details" })).toBeVisible();
  await page.click("#undo");
  await expect(node(page, "Detail View")).toHaveCount(3);
});

test("a double-click opens the view; a sketch stays closed", async ({ page }) => {
  await open(page);
  await node(page, "A Sketch").first().dblclick({ position: OFF_TEXT });
  await expect(page.locator("#status")).toContainText("does not show them yet");
  await expect(page.locator("#canvas svg g.node")).toHaveCount(8);

  // On the text too, unlike the name of an element.
  await node(page, "Detail View")
    .first()
    .dblclick({ position: { x: 60, y: 12 } });
  await expect(page.locator("#canvas svg g.node")).toHaveCount(1);
  await expect(node(page, "Customer")).toBeVisible();

  await page.locator("#tree .item.view", { hasText: "Overview" }).click();
  await node(page, "Detail View").first().click({ button: "right", position: OFF_TEXT });
  await page.getByRole("menuitem", { name: "Open View" }).click();
  await expect(node(page, "Customer")).toBeVisible();
});
