// A file is data: whatever it holds, opening it must not run code in the page.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { crc32 } from "node:zlib";
import { expect, test } from "./test";

const BASIC = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/basic.archimate");

test("colours that are none are drawn as the default, not as markup", async ({ page }) => {
  const evil = "&quot;&gt;&lt;image href=&quot;x&quot; onerror=&quot;window.hacked=1&quot;/&gt;";
  const xml = (await fs.readFile(BASIC, "utf8"))
    .replace('name="Customer"', `name="${evil}"`)
    .replaceAll(/ (fill|line|font)Color="[^"]*"/g, "")
    .replaceAll(
      /<child xsi:type="archimate:DiagramObject"/g,
      `<child fillColor="${evil}" lineColor="${evil}" fontColor="${evil}" xsi:type="archimate:DiagramObject"`,
    )
    .replaceAll(/<sourceConnection /g, `<sourceConnection lineColor="${evil}" fontColor="${evil}" `);
  expect(xml.split("onerror").length).toBeGreaterThan(5);
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", { name: "evil.archimate", mimeType: "application/xml", buffer: Buffer.from(xml) });
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await expect(page.locator("#canvas g.node").first()).toBeVisible();
  await expect(page.locator("#canvas [onerror]")).toHaveCount(0);
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
});

/** A ZIP of `files`, stored as they are. */
function zip(files: Record<string, string>): Buffer {
  const parts: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text);
    const both = Buffer.alloc(26);
    both.writeUInt16LE(20, 0);
    both.writeUInt32LE(crc32(data), 10);
    both.writeUInt32LE(data.length, 14);
    both.writeUInt32LE(data.length, 18);
    both.writeUInt16LE(name.length, 22);
    const local = Buffer.concat([Buffer.from("PK\x03\x04"), both, Buffer.from(name), data]);
    const rest = Buffer.alloc(14);
    rest.writeUInt32LE(offset, 10);
    parts.push(local);
    directory.push(Buffer.concat([Buffer.from("PK\x01\x02\x14\0"), both, rest, Buffer.from(name)]));
    offset += local.length;
  }
  const end = Buffer.alloc(18);
  end.writeUInt16LE(parts.length, 4);
  end.writeUInt16LE(parts.length, 6);
  end.writeUInt32LE(Buffer.concat(directory).length, 8);
  end.writeUInt32LE(offset, 12);
  return Buffer.concat([...parts, ...directory, Buffer.from("PK\x05\x06"), end]);
}

test("images are pictures, whatever their files hold", async ({ page }) => {
  const evil = `<script>top.hacked=1</script><rect width="90" height="50" fill="#ff0000" onload="top.hacked=1"/><image href="https://example.com/seen.png" width="1" height="1"/>`;
  const xml = (await fs.readFile(BASIC, "utf8"))
    .replace('xsi:type="archimate:Group"', 'xsi:type="archimate:Group" imagePath="images/a.png"')
    .replace('xsi:type="archimate:Note"', 'xsi:type="archimate:Note" imagePath="images/b.png"');
  const buffer = zip({
    "model.xml": xml,
    // SVG under the name of a PNG, and a page.
    "images/a.png": `<svg xmlns="http://www.w3.org/2000/svg" width="90" height="50">${evil}</svg>`,
    "images/b.png": `<!doctype html><title>x</title>${evil}`,
  });
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("example.com")) asked.push(r.url());
  });
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", { name: "evil.archimate", mimeType: "application/zip", buffer });
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  const image = page.locator("#canvas image");
  await expect(image).toHaveCount(1);
  await expect(image).toHaveAttribute("href", /^data:image\/svg\+xml;base64,/);
  await page.locator("#canvas").screenshot({ path: "test-results/screens/75-canvas.png" });
  for (const format of ["svg", "png", "pdf"]) {
    await page.click("#export-menu");
    await page.locator(".menu").getByRole("menuitem", { name: "View as Image…" }).click();
    await page.locator("dialog select").first().selectOption(format);
    const download = page.waitForEvent("download");
    await page.locator("dialog button.primary").click();
    const file = await fs.readFile(await (await download).path());
    await fs.writeFile(`test-results/screens/75-images.${format}`, file);
    if (format === "svg") expect(file.toString()).toContain('href="data:image/svg+xml;base64,');
  }
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
  expect(asked).toEqual([]);
});
