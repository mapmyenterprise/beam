// Export a view as PNG, JPEG, SVG and PDF. Sizes are checked against Archi's own render of the
// same view (tests/fixtures/expected/specializations-main-view.png, 880 x 640 at scale 1).
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const FIXTURES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/expected");

async function openSpecializations(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", path.join(FIXTURES, "specializations.archimate"));
  await expect(page.locator("#status")).toContainText("Fixture Basic");
}

async function exportAs(page: Page, format: string, scale?: number) {
  await page.click("#export-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
  const dlg = page.locator("dialog.image-export-dialog");
  await dlg.locator("#image-format").selectOption(format);
  if (scale) await dlg.locator("#image-scale").fill(String(scale));
  const [download] = await Promise.all([page.waitForEvent("download"), dlg.getByRole("button", { name: "Export" }).click()]);
  return { name: download.suggestedFilename(), bytes: await fs.readFile(await download.path()) };
}

const pngSize = (b: Buffer) => [b.readUInt32BE(16), b.readUInt32BE(20)];

/** JPEG size from the first start-of-frame marker. */
function jpegSize(b: Buffer) {
  let i = 2;
  while (i < b.length) {
    const marker = b[i + 1];
    const len = b.readUInt16BE(i + 2);
    if (marker >= 0xc0 && marker <= 0xc3) return [b.readUInt16BE(i + 7), b.readUInt16BE(i + 5)];
    i += 2 + len;
  }
  return [0, 0];
}

test("PNG at 100 % has the size of Archi's export; 200 % keeps a 10 px margin", async ({ page }) => {
  await openSpecializations(page);
  const archi = pngSize(await fs.readFile(path.join(FIXTURES, "specializations-main-view.png")));
  const png = await exportAs(page, "png");
  expect(png.name).toBe("Main View.png");
  expect(pngSize(png.bytes)).toEqual(archi);
  await fs.mkdir("test-results/screens", { recursive: true });
  await fs.writeFile("test-results/screens/70-export-main-view.png", png.bytes);

  const big = await exportAs(page, "png", 200);
  // Content 860 x 620 at 2x plus 10 px margin on each side.
  expect(pngSize(big.bytes)).toEqual([(archi[0] - 20) * 2 + 20, (archi[1] - 20) * 2 + 20]);
});

test("JPEG, SVG and PDF exports", async ({ page }) => {
  await openSpecializations(page);
  const jpg = await exportAs(page, "jpeg");
  expect(jpg.name).toBe("Main View.jpg");
  expect(jpegSize(jpg.bytes)).toEqual([880, 640]);

  const svg = await exportAs(page, "svg");
  const text = svg.bytes.toString("utf8");
  expect(text).toContain('viewBox="30 30 880 640"');
  expect(text).toMatch(/<image [^>]*href="data:image\/png;base64,/);
  expect(text).not.toContain("conn-hit");

  const pdf = await exportAs(page, "pdf");
  expect(pdf.bytes.subarray(0, 5).toString("latin1")).toBe("%PDF-");
  // One page, the size of the view (points).
  const box = pdf.bytes
    .toString("latin1")
    .match(/\/MediaBox \[([^\]]*)\]/)?.[1]
    .trim()
    .split(/\s+/)
    .map(Number);
  expect(box).toEqual([0, 0, 880, 640]);
});
