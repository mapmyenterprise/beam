// Connection label positions and plain-connection styles (story 105) on the canvas and in the inspector.
// The positions themselves are compared with Archi's in Rust (connection_labels_oracle.rs).
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const FIXTURES = new URL("../../tests/fixtures/", import.meta.url);
const expected = readFileSync(new URL("expected/connection-labels.txt", FIXTURES), "utf8")
  .trim()
  .split("\n")
  .map((l) => Object.fromEntries(l.split("|").map((f) => [f.slice(0, f.indexOf("=")), f.slice(f.indexOf("=") + 1)])));

async function open(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", {
    name: "connection-labels.archimate",
    mimeType: "application/xml",
    buffer: readFileSync(new URL("connection-labels.archimate", FIXTURES)),
  });
  await expect(page.locator("#canvas svg g.conn")).toHaveCount(70);
}

test("labels sit where Archi puts them", async ({ page }) => {
  await open(page);
  const boxes = new Map(
    await page
      .locator("#canvas svg .conn-label")
      .evaluateAll((l) => l.map((e) => [e.getAttribute("data-id")!, e.getAttribute("data-text")!.split(" ").map(Number)] as const)),
  );
  for (const r of expected.filter((r) => r.position)) {
    const [ax, ay, aw, ah] = r.box.split(",").map(Number);
    // The cut in the line is 1 px wider than the text on both sides.
    const [x, y, w, h] = boxes.get(r.conn)!;
    const [left, width] = [x + 1, w - 2];
    // The browser's text is not as wide as Archi's: one side (or the middle) is where Archi has it.
    const nearest = (a: number, size: number, b: number, sizeB: number) => Math.min(...[0, 0.5, 1].map((f) => Math.abs(a + f * size - (b + f * sizeB))));
    expect(nearest(left, width, ax, aw), `${r.case}: x`).toBeLessThanOrEqual(1);
    expect(nearest(y, h, ay, ah), `${r.case}: y`).toBeLessThanOrEqual(1);
  }
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/105-connection-labels.png` });
});

test("plain connections have Archi's line styles and arrowheads", async ({ page }) => {
  await open(page);
  await page.locator("#tree").getByText("Lines", { exact: true }).dblclick();
  await expect(page.locator("#canvas svg g.conn")).toHaveCount(55);
  const drawn = new Map(
    await page.locator("#canvas svg .conn-hit").evaluateAll((l) =>
      l.map((e) => {
        const g = e.previousElementSibling!;
        return [
          e.getAttribute("data-id")!,
          {
            dash: g.querySelector("polyline")!.getAttribute("stroke-dasharray") ?? "",
            heads: [...g.querySelectorAll("g > g > *")].map((d) =>
              d.tagName === "polyline" ? "line" : d.getAttribute("fill") === "#ffffff" ? "hollow" : "fill",
            ),
          },
        ] as const;
      }),
    ),
  );
  const head = (s: string) => (s === "-" ? [] : [s.startsWith("Polyline") ? "line" : s.includes("255,255,255") ? "hollow" : "fill"]);
  for (const r of expected.filter((r) => r.type)) {
    const dash = ({ "": "", "4": "4 4", "1,4": "1 4" } as Record<string, string>)[r.dash];
    expect(drawn.get(r.conn), r.case).toEqual({ dash, heads: [...head(r.source), ...head(r.target)] });
  }
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/105-connection-lines.png` });

  // The inspector sets the three parts of the type one by one.
  const first = expected.find((r) => r.case === "solid - -")!.conn;
  await page.locator(`#canvas svg .conn-label[data-id="${first}"]`).click();
  const insp = page.locator("#inspector .insp-appear");
  const line = page.locator(`#canvas svg g.conn:has(+ .conn-hit[data-id="${first}"])`);
  await insp.locator('[data-field="lineStyle"]').selectOption({ label: "Dashed" });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Connection Line Type (Ctrl+Z)");
  await insp.locator('[data-field="targetArrow"]').selectOption({ label: "Hollow" });
  await insp.locator('[data-field="sourceArrow"]').selectOption({ label: "Line" });
  await expect(line.locator("polyline").first()).toHaveAttribute("stroke-dasharray", "4 4");
  await expect(line.locator('polygon[fill="#ffffff"]')).toHaveCount(1);
  await expect(line.locator("polyline")).toHaveCount(2);
  await insp.locator('[data-field="lineStyle"]').selectOption({ label: "Solid" });
  await expect(line.locator("[stroke-dasharray]")).toHaveCount(0);
  await expect(insp.locator('[data-field="targetArrow"]')).toHaveValue("16");
  await page.locator("#inspector").screenshot({ path: `${SCREENS}/105-inspector.png` });
});

test("the inspector moves a label; the offset is for the middle only", async ({ page }) => {
  await open(page);
  const conn = expected.find((r) => r.case === "off 2")!.conn;
  const label = page.locator(`#canvas svg .conn-label[data-id="${conn}"]`);
  const y = async () => Number(await label.getAttribute("y"));
  const middle = await y();
  await label.click();
  const insp = page.locator("#inspector .insp-appear");
  // A relationship's line style and arrows follow from its type.
  await expect(insp.locator('[data-field="targetArrow"]')).toHaveCount(0);
  await insp.locator('[data-field="textRelativePosition"]').selectOption({ label: "North" });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Connection Text Anchor (Ctrl+Z)");
  expect(await y()).toBeLessThan(middle - 8);
  await insp.locator('[data-field="textPosition"]').selectOption({ label: "Target" });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Connection Text Position (Ctrl+Z)");
  await expect(insp.locator('[data-field="textRelativePosition"]')).toBeDisabled();
  expect(await y()).toBeGreaterThan(middle);
});
