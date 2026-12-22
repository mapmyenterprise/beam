// Notation details against real Archi: opens tests/fixtures/notation-extras.archimate (built by
// tests/build-fixture-notation-extras.ajs) and screenshots each view to
// test-results/screens/notation-extras-<view>.png. Archi's own renderings of the same views are
// tests/fixtures/notation/extras-<view>.png: compare them side by side. The checks below read the
// SVG the canvas draws (backlog 95, 96, 100, 101, 106, 125).
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const FIXTURES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures");
const VIEWS: [string, string][] = [
  ["Junctions", "junctions"],
  ["Borders", "borders"],
  ["Line colours", "line-colours"],
  ["Legend", "legend"],
];

async function openView(page: Page, title: string, file = "notation-extras.archimate", model = "Fixture Notation Extras") {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", path.join(FIXTURES, file));
  await expect(page.locator("#status")).toContainText(model);
  await page.locator("#tree .item.view", { hasText: new RegExp(`^${title}$`) }).click();
  await expect(page.locator("#tree .item.view.active")).toHaveText(title);
}

const node = (page: Page, name: string) => page.locator(`#canvas g.node[data-name="${name}"]`).first();

/** Screen centre of a figure (from its data-bounds and the SVG's zoom). */
async function centre(page: Page, name: string) {
  const [x, y, w, h] = (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);
  const svg = page.locator("#canvas svg");
  const r = (await svg.boundingBox())!;
  const z = await svg.evaluate((s) => Number(s.getAttribute("width")) / Number(s.getAttribute("viewBox")!.split(" ")[2]));
  return { x: r.x + (x + w / 2) * z, y: r.y + (y + h / 2) * z };
}

async function click(page: Page, name: string, modifier?: "Shift") {
  await node(page, name).evaluate((e) => e.scrollIntoView({ block: "center", inline: "center" }));
  const c = await centre(page, name);
  if (modifier) await page.keyboard.down(modifier);
  await page.mouse.click(c.x, c.y);
  if (modifier) await page.keyboard.up(modifier);
}

const field = (page: Page, name: string) => page.locator(`#inspector [data-field="${name}"]`);

async function savedXml(page: Page) {
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  return fs.readFile(await download.path(), "utf8");
}

/** Ctrl+Z with the focus out of the inspector's fields. */
async function undo(page: Page) {
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press("Control+z");
}

test.describe("screens at Archi's 150 %", () => {
  // Archi rendered the references at this machine's 150 % display scale; match it for like-for-like images.
  test.use({ deviceScaleFactor: 1.5, viewport: { width: 1400, height: 1800 } });
  for (const [title, file] of VIEWS) {
    test(`notation extras: ${title}`, async ({ page }) => {
      await openView(page, title);
      await page.locator("#canvas svg").screenshot({ path: `test-results/screens/notation-extras-${file}${process.env.SCREEN_TAG ?? ""}.png` });
    });
  }
});

test("an Or junction is an outline in the line colour, an And junction is filled (96)", async ({ page }) => {
  await openView(page, "Junctions");
  const and = node(page, "And 15").locator("ellipse");
  await expect(and).toHaveClass("junction-and");
  await expect(and).toHaveAttribute("fill", "#000000");
  // Or: no fill, the line colour derived from the (black) fill.
  const or = node(page, "Or 15").locator("ellipse");
  await expect(or).toHaveClass("junction-or");
  await expect(or).toHaveAttribute("fill", "none");
  await expect(or).toHaveAttribute("stroke", "#000000");
  // 15 px: the 1-px outline stays inside the bounds (radius (15 - 1) / 2).
  await expect(or).toHaveAttribute("rx", "7");
  // A red fill: And filled red; Or outlined in the derived line colour (red × 0.7).
  await expect(node(page, "And red").locator("ellipse")).toHaveAttribute("fill", "#ff0000");
  await expect(node(page, "Or red").locator("ellipse")).toHaveAttribute("stroke", "#b20000");
  await expect(node(page, "Or red").locator("ellipse")).toHaveAttribute("fill", "none");

  // The SVG export draws the same outline.
  await page.click("#export-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
  const dlg = page.locator("dialog.image-export-dialog");
  await dlg.locator("#image-format").selectOption("svg");
  const [svg] = await Promise.all([page.waitForEvent("download"), dlg.getByRole("button", { name: "Export" }).click()]);
  const text = await fs.readFile(await svg.path(), "utf8");
  expect(text.match(/class="junction-or"[^>]*fill="none"/g)?.length).toBe(7);
  expect(text.match(/class="junction-and"/g)?.length).toBe(3);

  // And the PNG export (looked at in the screens folder).
  await page.click("#export-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
  await dlg.locator("#image-format").selectOption("png");
  const [png] = await Promise.all([page.waitForEvent("download"), dlg.getByRole("button", { name: "Export" }).click()]);
  await fs.mkdir("test-results/screens", { recursive: true });
  await fs.copyFile(await png.path(), "test-results/screens/notation-extras-junctions-export.png");
});

test("a junction has no resize handles but still moves (125)", async ({ page }) => {
  await openView(page, "Junctions");
  const before = await node(page, "Or 30").getAttribute("data-bounds");
  const c = await centre(page, "Or 30");
  await page.mouse.click(c.x, c.y);
  await expect(page.locator("#canvas rect.selection")).toHaveCount(1);
  await expect(page.locator("#canvas rect.handle")).toHaveCount(0);
  // Another figure does get the eight handles.
  const s = await centre(page, "Start");
  await page.mouse.click(s.x, s.y);
  await expect(page.locator("#canvas rect.handle")).toHaveCount(8);

  // Drag the junction by 40 px: it moves, its size stays 30 x 30.
  await page.mouse.move(c.x, c.y);
  await page.mouse.down();
  await page.mouse.move(c.x + 20, c.y + 10, { steps: 4 });
  await page.mouse.move(c.x + 40, c.y + 20, { steps: 4 });
  await page.mouse.up();
  const [x0, y0] = before!.split(" ").map(Number);
  const [x1, y1, w1, h1] = (await node(page, "Or 30").getAttribute("data-bounds"))!.split(" ").map(Number);
  expect(x1).toBeGreaterThan(x0 + 20);
  expect(y1).toBeGreaterThan(y0 + 5);
  expect([w1, h1]).toEqual([30, 30]);
});

test("note and group border types, chosen for several notes at once (101)", async ({ page }) => {
  await openView(page, "Borders");
  const figure = (name: string) => node(page, name).locator("path, rect").first();
  await expect(figure("Dog Ear")).toHaveAttribute("d", /L/);
  // Rectangle: with an outline; None: the fill over the whole bounds without one.
  await expect(figure("Rectangle filled")).toHaveAttribute("stroke", /^#/);
  await expect(figure("None filled")).toHaveAttribute("stroke", "none");
  await expect(figure("None filled")).toHaveAttribute("width", "185");
  await expect(node(page, "Tabbed").locator("rect")).toHaveCount(2);
  // The second "Rectangle filled" is the group: one rectangle, no tab.
  await expect(page.locator('#canvas g.node[data-name="Rectangle filled"]').nth(1).locator("rect")).toHaveCount(1);

  // Two notes at once, one undo step.
  await click(page, "Dog Ear");
  await click(page, "Dog Ear filled", "Shift");
  const border = field(page, "borderType");
  await expect(border).toHaveValue("0");
  await expect(border.locator("option")).toHaveText(["Dog Ear", "Rectangle", "None"]);
  await page.screenshot({ path: "test-results/screens/inspector-border-type.png" });
  await border.selectOption("2");
  for (const name of ["Dog Ear", "Dog Ear filled"]) await expect(figure(name)).toHaveAttribute("stroke", "none");
  expect((await savedXml(page)).match(/borderType="2"/g)?.length).toBe(4);
  await undo(page);
  expect((await savedXml(page)).match(/borderType="2"/g)?.length).toBe(2);
  // A group offers Tabbed and Rectangle.
  await click(page, "Tabbed");
  await expect(border.locator("option")).toHaveText(["Tabbed", "Rectangle"]);
  await border.selectOption("1");
  await expect(node(page, "Tabbed").locator("rect")).toHaveCount(1);
});

test("a stored line colour counts only when it is not derived (106)", async ({ page }) => {
  await openView(page, "Line colours");
  const stroke = (name: string, colour: string) => expect(node(page, name).locator("[stroke]").first()).toHaveAttribute("stroke", colour);
  await stroke("Red stored, derived", "#b2b27e");
  await stroke("Red stored, not derived", "#ff0000");
  await stroke("None stored, not derived", "#5c5c5c");
  await stroke("Note: red stored, derived", "#b2b2b2");
  await stroke("Note: red stored, not derived", "#ff0000");
  await stroke("Group: red stored, derived", "#939696");
  await stroke("Group: red stored, not derived", "#ff0000");

  await click(page, "Red stored, derived");
  await expect(field(page, "deriveElementLineColor")).toBeChecked();
  await expect(field(page, "lineColor")).toBeDisabled();
  const features = async () => (await savedXml(page)).match(/<feature name="deriveElementLineColor" value="false"\/>/g)?.length ?? 0;
  const before = await features();
  await field(page, "deriveElementLineColor").uncheck();
  await stroke("Red stored, derived", "#ff0000");
  await expect(field(page, "lineColor")).toBeEnabled();
  await page.screenshot({ path: "test-results/screens/inspector-line-colour.png" });
  expect(await features()).toBe(before + 1);
  await field(page, "deriveElementLineColor").check();
  await stroke("Red stored, derived", "#b2b27e");
  expect(await features()).toBe(before);

  await page.locator("#tree .item.view", { hasText: /^Junctions$/ }).click();
  const or = (name: string) => node(page, name).locator("ellipse");
  await expect(or("Or blue line")).toHaveAttribute("stroke", "#0000ff");
  await expect(or("Or no line colour")).toHaveAttribute("stroke", "#000000");
  await expect(or("Or wide")).toHaveAttribute("stroke-width", "3");
  await expect(or("Or wide")).toHaveAttribute("rx", "13.5");
});

test("a legend lists what the view shows and follows it (100)", async ({ page }) => {
  await openView(page, "Legend");
  const legend = page.locator("#canvas g.node.legend");
  await expect(legend).toHaveCount(3);
  const first = legend.first().locator("text");
  await expect(first).toHaveText([
    "Capability",
    "Business Actor",
    "Business Object",
    "Business Process",
    "Customer",
    "Application Component",
    "Application Service",
    "Node",
    "Goal",
    "Work Package",
    "Access relation",
    "Assignment relation",
    "Owner",
    "Realization relation",
    "Serving relation",
  ]);
  // Live: the goal leaves the view, then comes back.
  await click(page, "Sell more");
  await page.keyboard.press("Delete");
  await expect(first.filter({ hasText: /^Goal$/ })).toHaveCount(0);
  await undo(page);
  await expect(first.filter({ hasText: /^Goal$/ })).toHaveCount(1);

  // The options in the inspector write Archi's feature string.
  await click(page, "Legend");
  await expect(field(page, "legend-rowsPerColumn")).toHaveValue("15");
  await expect(field(page, "borderType")).toHaveCount(0);
  await expect(field(page, "textAlignment")).toHaveCount(0);
  await field(page, "legend-relations").uncheck();
  await expect(first).toHaveCount(11);
  await field(page, "legend-sortMethod").selectOption({ label: "Name" });
  await field(page, "legend-colorScheme").selectOption({ label: "None" });
  await field(page, "legend-rowsPerColumn").fill("6");
  await field(page, "legend-rowsPerColumn").press("Tab");
  await field(page, "legend-widthOffset").fill("-300");
  await field(page, "legend-widthOffset").press("Tab");
  // Width offset clamped to Archi's -200.
  await expect(field(page, "legend-widthOffset")).toHaveValue("-200");
  await page.screenshot({ path: "test-results/screens/inspector-legend.png" });
  expect(await savedXml(page)).toContain('<feature name="legend" value="display=13,rows=6,offset=-200,color=0,sort=0"/>');
});

test("a legend from the palette, fitted by Default Size (100)", async ({ page }) => {
  await openView(page, "Line colours");
  await page.locator('.palette-item[data-kind="Legend"]').click();
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  await page.mouse.click(svg.x + 20, svg.y + 330);
  const legend = page.locator("#canvas g.node.legend");
  await expect(legend.locator("text")).toHaveText(["Business Actor", "Application Component"]);
  await expect(legend).toHaveAttribute("data-bounds", /210 320$/);
  const xml = await savedXml(page);
  expect(xml).toMatch(/<child xsi:type="archimate:Note" id="[^"]*" name="Legend" textAlignment="1">/);
  expect(xml.match(/value="display=15,rows=15,offset=0,color=1,sort=1"/g)?.length).toBe(2);
  await page.click("#arrange-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "Default Size" }).click();
  // Two rows of 22 px between margins of 5 px.
  await expect(legend).toHaveAttribute("data-bounds", / 54$/);
  await page.locator("#canvas svg").screenshot({ path: "test-results/screens/legend-new.png" });
});

test.describe("every concept type in a legend, at Archi's 150 %", () => {
  test.use({ deviceScaleFactor: 1.5, viewport: { width: 1700, height: 1500 } });
  test("legend with all types (100)", async ({ page }) => {
    // Archi's rendering: tests/fixtures/notation/legend-all.png.
    await openView(page, "All types", "legend-all.archimate", "Fixture Legend");
    const legend = page.locator("#canvas g.node.legend");
    await expect(legend.first().locator("text")).toHaveCount(72);
    // Behind the icons: the layer colour in the first legend (scheme Core), nothing in the second (None).
    await expect(legend.first().locator('[fill="#c9e7b7"]')).not.toHaveCount(0);
    await expect(legend.nth(1).locator('[fill="#c9e7b7"]')).toHaveCount(0);
    await page.locator("#canvas svg").screenshot({ path: "test-results/screens/legend-all.png" });
  });
});
