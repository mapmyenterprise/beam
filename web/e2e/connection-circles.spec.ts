// A connection never starts or ends at itself, directly or over others (story 178): the canvas says why it refuses that.
// A model of an earlier version that has such a circle is shown with every connection, so that it can be resolved.
// The rules are tested in crates/archimate-core/tests/connection_circles.rs.
import { readFileSync } from "node:fs";
import { expectWholeHint } from "./hint-line";
import { expect, test, type Page } from "./test";

const SCREENS = "test-results/screens";
/** Serving C1, association C2 from C1 to Goal, association C3 from C2 to Owner. */
const FIXTURE = readFileSync(new URL("../../tests/fixtures/conn-from-conn.archimate", import.meta.url), "utf8");
const C1 = "id-c36301695e5c4f13884db8f1d684585f";
const C2 = "id-ab6a5e208e874e8bb8aa97cfa6f410a1";
const C3 = "id-6d8ec82ceb0d4e259ba6a376a9a35050";
const GOAL = "id-d00ee1b27441402d99ace4a02856aca6";
const [C1_REL, C2_REL, C3_REL] = ["id-73039946bed748ac95e7f1e17c63f8a6", "id-a3b161d3234c4ff99058f7255e90388e", "id-f8f0b974e05042e59d64fb3235e8cc1a"];

function replaced(xml: string, from: string, to: string) {
  expect(xml).toContain(from);
  return xml.replace(from, to);
}

async function open(page: Page, xml: string, lang = "en") {
  await page.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText(lang === "de" ? "Bereit." : "Ready.");
  await page.setInputFiles("#file", { name: "circle.archimate", mimeType: "application/xml", buffer: Buffer.from(xml) });
  await expect(page.locator("#status")).toContainText("Fixture Conn From Conn");
  await expect(page.locator(`svg .conn-hit[data-id="${C2}"]`)).toHaveCount(1);
}

/** Where the line of a connection is half way. */
async function middle(page: Page, id: string) {
  return page.locator(`svg .conn-hit[data-id="${id}"]`).evaluate((line: SVGPolylineElement) => {
    const p = line.getPointAtLength(line.getTotalLength() * 0.4).matrixTransform(line.getScreenCTM()!);
    return { x: p.x, y: p.y };
  });
}

/** Select connection `id` and drag its source end to `to`. */
async function dragSource(page: Page, id: string, to: { x: number; y: number }) {
  const at = await middle(page, id);
  await page.mouse.click(at.x, at.y);
  const end = (await page.locator(`svg .conn-end[data-end="source"]`).boundingBox())!;
  await page.mouse.move(end.x + end.width / 2, end.y + end.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 8 });
  await page.mouse.up();
}

for (const [lang, message] of [
  ["en", "That would make a circle: the relationship would start or end at itself, directly or over others"],
  ["de", "Das ergäbe einen Kreis: Die Beziehung würde an sich selbst beginnen oder enden, direkt oder über andere"],
]) {
  test(`a connection is not dropped on one that starts at it (${lang})`, async ({ page }) => {
    await open(page, FIXTURE, lang);
    const count = await page.locator("svg .conn-hit").count();
    await dragSource(page, C2, await middle(page, C3));
    await expectWholeHint(page, message);
    await expect(page.locator("svg .conn-hit")).toHaveCount(count);
    await expect(page.locator("#undo")).toBeDisabled();
    await page.screenshot({ path: `${SCREENS}/178-refused-${lang}.png` });
  });
}

test("a circle that is there is shown whole and can be resolved", async ({ page }) => {
  const connections = replaced(FIXTURE, `source="${C1}" target="${GOAL}"`, `source="${C3}" target="${GOAL}"`);
  await open(page, replaced(connections, `id="${C2_REL}" source="${C1_REL}"`, `id="${C2_REL}" source="${C3_REL}"`));
  const count = (FIXTURE.match(/<sourceConnection/g) ?? []).length;
  await expect(page.locator("svg .conn-hit")).toHaveCount(count);
  await page.screenshot({ path: `${SCREENS}/178-circle.png` });

  await dragSource(page, C2, await middle(page, C1));
  await expect(page.locator("#hint")).toHaveText("");
  await expect(page.locator("#undo")).toBeEnabled();
  await expect(page.locator("svg .conn-hit")).toHaveCount(count);
  await page.screenshot({ path: `${SCREENS}/178-resolved.png` });
});
