// Images and icons on figures (story 107): what the canvas shows and the inspector's image settings. The positions
// are compared with Archi's in Node (web/unit/figure-image.test.mjs), the file in Rust (figure_images_oracle.rs).
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const FIXTURES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures");
const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const image = (page: Page, name: string) => node(page, name).locator(".figure-image image");
/** Business Actor's icon: its head. */
const icon = (page: Page, name: string) => node(page, name).locator("ellipse");

async function open(page: Page, view: string, nodes: number) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", path.join(FIXTURES, "expected/figure-images.archimate"));
  await page.locator("#tree .item.view", { hasText: view }).click();
  await expect(page.locator("#canvas svg g.node")).toHaveCount(nodes);
}

test("groups, notes and view references show their image too", async ({ page }) => {
  await open(page, "Types", 148);
  await expect(page.locator("#canvas svg .figure-image image")).toHaveCount(148);
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/107-image-types.png` });
});

test("the type icon shows if there is no image, always or never", async ({ page }) => {
  await open(page, "Settings", 19);
  for (const [name, icons, images] of [
    ["Icon 0", 1, 0],
    ["Icon 1", 1, 0],
    ["Icon 2", 0, 0],
    ["Image, icon 0", 0, 1],
    ["Image, icon 1", 1, 1],
    ["Image, icon 2", 0, 1],
  ] as const) {
    await expect(icon(page, name), name).toHaveCount(icons);
    await expect(image(page, name), name).toHaveCount(images);
  }
  await page.locator("#canvas").screenshot({ path: `${SCREENS}/107-image-settings.png` });
});

test("the inspector sets source, image, position and icon", async ({ page }) => {
  await open(page, "Settings", 19);
  const insp = page.locator("#inspector .insp-appear");
  const undo = page.locator("#undo");
  await node(page, "Icon 0").click({ position: { x: 20, y: 60 } });
  const choose = insp.locator('[data-field="chooseImage"]');
  await expect(choose).toBeDisabled();
  await insp.locator('[data-field="imageSource"]').selectOption({ label: "Custom" });
  await expect(undo).toHaveAttribute("title", "Undo Image Source (Ctrl+Z)");

  // An image the model has.
  await choose.click();
  await expect(page.locator("dialog .spec-images button")).toHaveCount(2);
  await page.locator("dialog .spec-images button").first().click();
  await expect(undo).toHaveAttribute("title", "Undo Set Image (Ctrl+Z)");
  await expect(image(page, "Icon 0")).toHaveCount(1);
  await expect(icon(page, "Icon 0")).toHaveCount(0);

  await insp.locator('[data-field="iconVisible"]').selectOption({ label: "Always" });
  await expect(icon(page, "Icon 0")).toHaveCount(1);
  const x = Number(await image(page, "Icon 0").getAttribute("x"));
  await insp.locator('[data-field="imagePosition"]').selectOption({ label: "Bottom Left" });
  await expect(undo).toHaveAttribute("title", "Undo Icon Position (Ctrl+Z)");
  expect(Number(await image(page, "Icon 0").getAttribute("x"))).toBeLessThan(x);
  await page.locator("#inspector").evaluate((e) => (e.scrollTop = 200));
  await page.locator("#inspector").screenshot({ path: `${SCREENS}/107-inspector.png` });

  await insp.getByRole("button", { name: "Remove Image" }).click();
  await expect(undo).toHaveAttribute("title", "Undo Clear Image (Ctrl+Z)");
  await expect(image(page, "Icon 0")).toHaveCount(0);

  // A file; the saved archive holds it.
  await choose.click();
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.getByRole("button", { name: "Open from File…" }).click()]);
  await chooser.setFiles({
    name: "dot.gif",
    mimeType: "image/gif",
    buffer: Buffer.from("R0lGODlhAQABAIAAAP8AAAAAACH5BAAAAAAALAAAAAABAAEAAAICRAEAOw==", "base64"),
  });
  await expect(image(page, "Icon 0")).toHaveCount(1);
  await expect(image(page, "Icon 0")).toHaveAttribute("width", "1");
  await page.click("#undo");
  await expect(image(page, "Icon 0")).toHaveCount(0);
});

test("an image object gets another image", async ({ page }) => {
  await open(page, "Settings", 19);
  const object = page.locator('#canvas svg g.node[data-bounds="640 20 120 90"]');
  const before = await object.locator("image").getAttribute("href");
  await object.click();
  const insp = page.locator("#inspector .insp-appear");
  await expect(insp.locator('[data-field="imagePosition"]')).toHaveCount(0);
  await insp.locator('[data-field="chooseImage"]').click();
  const images = page.locator("dialog .spec-images button");
  const urls = await images.locator("img").evaluateAll((l) => l.map((i) => i.getAttribute("src")));
  await images.nth(urls.findIndex((u) => u !== before)).click();
  await expect(object.locator("image")).not.toHaveAttribute("href", before!);
});
