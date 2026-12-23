// Relationship and junction attributes in the inspector (backlog 95), as Archi's
// AccessRelationshipSection, InfluenceRelationshipSection, AssociationRelationshipSection and
// JunctionTypeSection: the saved file must hold exactly what Archi writes (checked against Archi in
// crates/archimate-core/tests/notation_extras.rs); a multi-selection changes in one undo step.
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const FIXTURES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures");

async function open(page: Page, file: string, model: string, view: string) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", path.join(FIXTURES, file));
  await expect(page.locator("#status")).toContainText(model);
  await page.locator("#tree .item.view", { hasText: new RegExp(`^${view}$`) }).click();
  await expect(page.locator("#tree .item.view.active")).toHaveText(view);
}

/** Click a quarter along the first segment of the connection whose relationship has this name. */
async function clickConn(page: Page, name: string, modifiers: "Shift"[] = []) {
  const hit = page.locator("#canvas .conn-hit", { has: page.locator("title", { hasText: `"${name}"` }) });
  await hit.evaluate((e) => e.scrollIntoView({ block: "center", inline: "center" }));
  const [[x1, y1], [x2, y2]] = (await hit.getAttribute("points"))!.split(" ").map((p) => p.split(",").map(Number));
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  // mouse.click has no modifiers option: hold the keys around it.
  for (const m of modifiers) await page.keyboard.down(m);
  await page.mouse.click(svg.x + x1 + (x2 - x1) / 4, svg.y + y1 + (y2 - y1) / 4);
  for (const m of modifiers) await page.keyboard.up(m);
}

async function savedXml(page: Page) {
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  return readFile(await download.path(), "utf8");
}

/** The `<element>` start tag of the concept with this name in a saved file. */
function elementTag(xml: string, name: string): string {
  const tag = xml.match(new RegExp(`<element [^>]*name="${name}"[^>]*>`))?.[0];
  expect(tag, name).toBeTruthy();
  return tag!;
}

const field = (page: Page, name: string) => page.locator(`#inspector [data-field="${name}"]`);

test("access type on two relationships at once, one undo step", async ({ page }) => {
  await open(page, "notation.archimate", "Fixture Notation", "Relationships");
  await clickConn(page, "Access write");
  await expect(field(page, "accessType")).toHaveValue("0");
  // Archi's combo order: Access, Read, Write, Read/Write.
  await expect(field(page, "accessType").locator("option")).toHaveText(["Access", "Read", "Write", "Read/Write"]);
  await clickConn(page, "Access read", ["Shift"]);
  await page.screenshot({ path: "test-results/screens/inspector-access-type.png" });
  await field(page, "accessType").selectOption("3");
  await expect(field(page, "accessType")).toHaveValue("3");

  let xml = await savedXml(page);
  expect(elementTag(xml, "Access write")).toContain('accessType="3"');
  expect(elementTag(xml, "Access read")).toContain('accessType="3"');

  // One undo step for both; Write is Archi's default, written as no attribute.
  await page.locator("#canvas").click({ position: { x: 5, y: 5 } });
  await page.keyboard.press("Control+z");
  xml = await savedXml(page);
  expect(elementTag(xml, "Access write")).not.toContain("accessType");
  expect(elementTag(xml, "Access read")).toContain('accessType="1"');
});

test("influence strength and directed association", async ({ page }) => {
  await open(page, "notation.archimate", "Fixture Notation", "Relationships");
  await clickConn(page, "Influence");
  await expect(field(page, "strength")).toHaveValue("++");
  await field(page, "strength").fill("+5");
  await field(page, "strength").press("Enter");
  await expect(field(page, "strength")).toHaveValue("+5");
  // The canvas label shows the strength (InfluenceConnectionFigure#setText).
  await expect(page.locator("#canvas g.conn text", { hasText: "+5" })).toHaveCount(1);
  expect(elementTag(await savedXml(page), "Influence")).toContain('strength="+5"');
  // Emptied: the attribute goes away (Archi's default "").
  await field(page, "strength").fill("");
  await field(page, "strength").press("Enter");
  expect(elementTag(await savedXml(page), "Influence")).not.toContain("strength");

  await clickConn(page, "Association");
  await expect(field(page, "directed")).not.toBeChecked();
  await field(page, "directed").check();
  expect(elementTag(await savedXml(page), "Association")).toContain('directed="true"');
  await field(page, "directed").uncheck();
  expect(elementTag(await savedXml(page), "Association")).not.toContain("directed");
});

test("junction type", async ({ page }) => {
  await open(page, "notation-extras.archimate", "Fixture Notation Extras", "Junctions");
  const and = page.locator('#canvas g.node[data-name="And 30"]');
  await and.locator("ellipse").click();
  await expect(field(page, "junctionType")).toHaveValue("and");
  await field(page, "junctionType").selectOption("or");
  await expect(and.locator("ellipse")).toHaveClass("junction-or");
  expect(elementTag(await savedXml(page), "And 30")).toContain('type="or"');
  await field(page, "junctionType").selectOption("and");
  await expect(and.locator("ellipse")).toHaveClass("junction-and");
  expect(elementTag(await savedXml(page), "And 30")).not.toContain(' type="');
});
