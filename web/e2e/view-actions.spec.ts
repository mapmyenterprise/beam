// Actions on the whole view (story 90g): Paste Special, select the same type, copy as image, print, full screen.
import { expect, test, type Page } from "./test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const item = (page: Page, name: RegExp) => page.locator(".menu").getByRole("menuitem", { name });

test("Paste Special shows the same concepts again instead of copying them", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  await node(page, "Buyer").click({ modifiers: ["Shift"] });
  await page.keyboard.press("Control+c");
  await page.keyboard.press("Control+Shift+v");
  await expect(node(page, "Customer")).toHaveCount(2);
  await expect(node(page, "Buyer")).toHaveCount(2);
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
  // The menu's entry does the same; one undo step each.
  await node(page, "Customer").last().click({ button: "right" });
  await item(page, /^Paste Special/).click();
  await expect(node(page, "Customer")).toHaveCount(3);
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await expect(node(page, "Customer")).toHaveCount(1);
});

test("Select Objects of Same Type", async ({ page }) => {
  await loadSample(page);
  // A second Business Actor on the view, and a relationship type that occurs once.
  await node(page, "Customer").click();
  await page.keyboard.press("Control+c");
  await page.keyboard.press("Control+v");
  await expect(node(page, "Customer (copy)")).toHaveCount(1);
  await node(page, "Customer (copy)").click({ button: "right" });
  await page.screenshot({ path: `${SCREENS}/90g-canvas-menu.png` });
  await item(page, /^Select Objects of Same Type/).click();
  await expect(page.locator("#canvas .selection")).toHaveCount(2);
  for (const name of ["Customer", "Customer (copy)"]) {
    const id = await node(page, name).getAttribute("data-id");
    await expect(page.locator(`#canvas .selection[data-id="${id}"]`)).toHaveCount(1);
  }
});

test("copy the view, and the Visualiser's graph, as an image", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await loadSample(page);
  const size = () =>
    page.evaluate(async () => {
      const [item] = await navigator.clipboard.read();
      const bitmap = await createImageBitmap(await item.getType("image/png"));
      return [bitmap.width, bitmap.height];
    });
  await node(page, "Customer").click();
  await page.keyboard.press("Control+Shift+c");
  await expect(page.locator("#hint")).toHaveText("Copied the view as an image");
  const view = await size();
  // Actual size with 10 px around the figures (the connections stay close to them).
  const box = await page.locator("#canvas svg g.node").evaluateAll((ns) => {
    const b = ns.map((n) => n.getAttribute("data-bounds")!.split(" ").map(Number));
    const span = (i: number) => Math.max(...b.map((r) => r[i] + r[i + 2])) - Math.min(...b.map((r) => r[i]));
    return [span(0), span(1)];
  });
  for (const i of [0, 1]) {
    expect(view[i]).toBeGreaterThanOrEqual(box[i] + 20);
    expect(view[i]).toBeLessThan(box[i] + 80);
  }

  await node(page, "Customer").click({ button: "right" });
  await item(page, /^Show in Visualiser/).click();
  await expect(page.locator("#visualiser svg g.node").first()).toBeVisible();
  await page.keyboard.press("Control+Shift+c");
  await expect.poll(size).not.toEqual(view);
});

test("print: tiled or fitted to the page", async ({ page }) => {
  await page.addInitScript(() => {
    window.print = () => void ((window as unknown as { printed: string }).printed = document.title);
    // The page itself may not read a blob: address (Content Security Policy).
    const create = URL.createObjectURL.bind(URL);
    const blobs = ((window as unknown as { blobs: Record<string, Blob> }).blobs = {});
    URL.createObjectURL = (blob: Blob) => {
      const url = create(blob);
      Object.assign(blobs, { [url]: blob });
      return url;
    };
  });
  await loadSample(page);
  await node(page, "Customer").click();
  await page.keyboard.press("Control+p");
  const dialog = page.locator(".print-dialog");
  await expect(dialog).toBeVisible();
  await dialog.locator("#print-orientation").selectOption("portrait");
  await expect(dialog.locator("#print-pages")).toHaveText("2 pages");
  await page.screenshot({ path: `${SCREENS}/90g-print-dialog.png` });
  await dialog.locator("#print-mode").selectOption("page");
  await expect(dialog.locator("#print-pages")).toHaveText("1 page");
  await dialog.locator("#print-mode").selectOption("tile");
  await dialog.getByRole("button", { name: "Print…" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { printed?: string }).printed)).toBe("Main View");
  // Only the drawing: no click areas or handles, which have no colour of their own outside the page's style.
  const picture = await page.evaluate(() =>
    (window as unknown as { blobs: Record<string, Blob> }).blobs[document.querySelector<HTMLImageElement>("#print-root img")!.src].text(),
  );
  expect(picture).toContain("performs");
  expect(picture).not.toMatch(/conn-label|conn-hit|class="handle"/);
  // What the printer gets: two A4 pages with nothing but the view.
  const pdf = (await page.pdf({ preferCSSPageSize: true, path: `${SCREENS}/90g-print.pdf` })).toString("latin1");
  expect(pdf.match(/\/Type\s*\/Page\b/g)).toHaveLength(2);
  // Printing ends with `afterprint`: the pages are gone.
  await expect(page.locator("#print-root")).toHaveCount(0);
});

test("full screen shows the editor and palette alone", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  await page.keyboard.press("F11");
  await expect(page.locator("#sidebar")).toBeHidden();
  await expect(page.locator("#inspector")).toBeHidden();
  await expect(page.locator("#palette")).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/90g-full-screen.png` });
  await page.locator("#zoom-level").click();
  await page.locator(".menu").getByRole("menuitemcheckbox", { name: "Show Palette" }).click();
  await expect(page.locator("#palette")).toBeHidden();
  await page.keyboard.press("F11");
  await expect(page.locator("#sidebar")).toBeVisible();
  await expect(page.locator("#palette")).toBeVisible();
});
