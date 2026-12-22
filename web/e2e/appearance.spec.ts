// Appearance of figures and connections (backlog 90e): Archi's own file with every setting renders
// as Archi draws it (compare test-results/screens/90e-appearance-archi.png with
// tests/fixtures/expected/appearance-view.png), and the inspector sets them. The file format is
// oracle-tested in crates/archimate-core/tests/appearance_oracle.rs.
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const FIXTURE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/expected/appearance.archimate");

const node = (page: Page, name: string) => page.locator(`#canvas g.node[data-name="${name}"]`).first();

async function openFixture(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", FIXTURE);
  await expect(page.locator("#status")).toContainText("Appearance");
  await page.locator("#tree .item.view", { hasText: "Appearance" }).click();
  await expect(node(page, "Styled Actor")).toBeVisible();
}

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

test("Archi's appearance settings render: gradient, opacity, line width and style, font, borders", async ({ page }) => {
  await openFixture(page);
  const actor = node(page, "Styled Actor");
  // The outline: heavy, dashed, blue (line colour not derived), at line alpha 60.
  const outline = actor.locator('[stroke="#3366cc"]').first();
  await expect(outline).toHaveAttribute("stroke-width", "3");
  await expect(outline).toHaveAttribute("stroke-dasharray", "8 4");
  await expect(outline).toHaveAttribute("stroke-opacity", String(Math.round((60 / 255) * 100) / 100));
  // The fill: a top-to-bottom gradient from the fill colour to white, at alpha 120.
  const body = actor.locator('[fill^="url(#gradient-"]').first();
  await expect(body).toHaveAttribute("fill-opacity", String(Math.round((120 / 255) * 100) / 100));
  const grad = actor.locator("linearGradient");
  await expect(grad.locator("stop").first()).toHaveAttribute("stop-color", "#ff8800");
  const [x1, y1, x2, y2] = await Promise.all(["x1", "y1", "x2", "y2"].map((a) => grad.getAttribute(a)));
  expect(x1).toBe(x2);
  expect(Number(y2)).toBeGreaterThan(Number(y1));
  // Icon colour, font and font colour.
  await expect(actor.locator('[stroke="#0000ff"]').first()).toBeVisible();
  const text = actor.locator("text").first();
  await expect(text).toHaveAttribute("fill", "#aa0000");
  expect(await text.evaluate((t) => getComputedStyle(t).fontFamily)).toContain("Arial");
  expect(await text.evaluate((t) => getComputedStyle(t).fontWeight)).toBe("700");

  // Gradient directions: left starts at the left edge, right at the right edge, bottom at the bottom.
  const dir = async (name: string) => {
    const g = node(page, name).locator("linearGradient");
    return Promise.all(["x1", "y1", "x2", "y2"].map(async (a) => Number(await g.getAttribute(a))));
  };
  const [lx1, , lx2] = await dir("Gradient Left");
  expect(lx2).toBeGreaterThan(lx1);
  const [rx1, , rx2] = await dir("Gradient Right");
  expect(rx2).toBeLessThan(rx1);
  const [, by1, , by2] = await dir("Gradient Bottom");
  expect(by2).toBeLessThan(by1);
  expect(
    await node(page, "Gradient Left")
      .locator("text")
      .first()
      .evaluate((t) => getComputedStyle(t).fontStyle),
  ).toBe("italic");
  await expect(node(page, "Gradient Bottom").locator('[stroke-dasharray="2 4"]').first()).toBeVisible();
  // Line style none: no outline. A Grouping set to solid has no dashes.
  await expect(node(page, "No Outline").locator('[stroke="none"]').first()).toBeAttached();
  await expect(node(page, "No Outline").locator('[fill="#b5ffff"]').first()).toHaveAttribute("fill-opacity", String(Math.round((200 / 255) * 100) / 100));
  await expect(node(page, "Solid Grouping").locator("[stroke-dasharray]")).toHaveCount(0);
  // Group as a rectangle (no tab), notes with a rectangle and without a border.
  await expect(node(page, "Rect Group").locator("rect")).toHaveCount(1);
  await expect(node(page, "Borderless note").locator('[stroke="none"]')).toHaveCount(1);
  // The image object's red border, two pixels wide; the connection: width 2, green Courier label.
  const image = page.locator('#canvas g.node:has(image[preserveAspectRatio="none"])');
  await expect(image.locator('rect[stroke="#ff0000"]')).toHaveAttribute("stroke-width", "2");
  await expect(page.locator("#canvas g.conn polyline").first()).toHaveAttribute("stroke-width", "2");
  const label = page.locator("#canvas g.conn text").first();
  await expect(label).toHaveAttribute("fill", "#008000");
  expect(await label.evaluate((t) => getComputedStyle(t).fontFamily)).toContain("Courier New");
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/90e-appearance-archi.png` });

  // Reset Image Aspect Ratio (context menu): the 200 x 150 image object gets the 2:1 of its image.
  await image.click();
  await image.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Arrange ▸" }).hover();
  await page.getByRole("menuitem", { name: "Reset Image Aspect Ratio" }).click();
  await expect(image).toHaveAttribute("data-bounds", "440 300 200 100");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Reset Image Aspect Ratio (Ctrl+Z)");
});

test("the inspector sets line width, opacity, gradient, line style, font and icon colour", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  const insp = page.locator("#inspector .insp-appear");
  const undo = page.locator("#undo");

  await insp.locator('[data-field="lineWidth"]').selectOption("3");
  await expect(undo).toHaveAttribute("title", "Undo Line Width (Ctrl+Z)");
  await expect(node(page, "Customer").locator('[stroke-width="3"]').first()).toBeVisible();

  await insp.locator('[data-field="alpha"]').fill("100");
  await insp.locator('[data-field="alpha"]').press("Enter");
  await expect(undo).toHaveAttribute("title", "Undo Change Opacity (Ctrl+Z)");
  await expect(
    node(page, "Customer")
      .locator(`[fill-opacity="${Math.round((100 / 255) * 100) / 100}"]`)
      .first(),
  ).toBeVisible();

  await insp.locator('[data-field="gradient"]').selectOption("1");
  await expect(undo).toHaveAttribute("title", "Undo Gradient (Ctrl+Z)");
  await expect(node(page, "Customer").locator("linearGradient")).toHaveCount(1);

  await insp.locator('[data-field="lineStyle"]').selectOption("2");
  await expect(undo).toHaveAttribute("title", "Undo Change Line Style (Ctrl+Z)");
  await expect(node(page, "Customer").locator('[stroke-dasharray="2 4"]').first()).toBeVisible();

  // The line colour is derived from the fill until that is switched off.
  await expect(insp.locator('[data-field="lineColor"]')).toBeDisabled();
  await insp.locator('[data-field="deriveElementLineColor"]').uncheck();
  await expect(undo).toHaveAttribute("title", "Undo Derive line colour (Ctrl+Z)");
  await insp.locator('[data-field="lineColor"]').fill("#00aa00");
  await expect(node(page, "Customer").locator('[stroke="#00aa00"]').first()).toBeVisible();

  await insp.locator('[data-field="iconColor"]').fill("#cc0000");
  await expect(undo).toHaveAttribute("title", "Undo Icon Colour (Ctrl+Z)");
  await expect(node(page, "Customer").locator('[stroke="#cc0000"]').first()).toBeVisible();

  await insp.locator('[data-field="fontName"]').selectOption("Georgia");
  await expect(undo).toHaveAttribute("title", "Undo Change Font (Ctrl+Z)");
  await insp.locator('[data-field="fontBold"]').check();
  await insp.locator('[data-field="fontSize"]').fill("12");
  await insp.locator('[data-field="fontSize"]').press("Enter");
  const text = node(page, "Customer").locator("text").first();
  await expect.poll(() => text.evaluate((t) => getComputedStyle(t).fontWeight)).toBe("700");
  expect(await text.evaluate((t) => getComputedStyle(t).fontFamily)).toContain("Georgia");
  expect(await text.evaluate((t) => getComputedStyle(t).fontSize)).toBe("16px");
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/90e-appearance-edit.png` });
  await page.locator("#inspector").evaluate((e) => (e.scrollTop = 0));
  await page.locator("#inspector").screenshot({ path: `${SCREENS}/90e-appearance-inspector.png` });

  // "Default" puts the font back (not stored).
  await insp
    .locator(".appear-row", { has: page.locator('[data-field="fontName"]') })
    .getByRole("button", { name: "Default" })
    .click();
  await expect.poll(() => text.evaluate((t) => getComputedStyle(t).fontWeight)).toBe("400");
});

test("groups and notes: border type, text alignment kept explicit", async ({ page }) => {
  await openFixture(page);
  await node(page, "Rect Group").click();
  const insp = page.locator("#inspector .insp-appear");
  await expect(insp.locator('[data-field="borderType"]')).toHaveValue("1");
  await insp.locator('[data-field="borderType"]').selectOption("0");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Border Type (Ctrl+Z)");
  await expect(node(page, "Rect Group").locator("rect")).toHaveCount(2);
  // Centre, then back to Left: a group stays left-aligned (Archi stores textAlignment 1 for it).
  await insp.locator('[data-field="textAlignment"]').selectOption("2");
  await insp.locator('[data-field="textAlignment"]').selectOption("1");
  await expect(node(page, "Rect Group").locator("text").first()).toHaveAttribute("text-anchor", "start");
  await expect(insp.locator('[data-field="textAlignment"]')).toHaveValue("1");
});
