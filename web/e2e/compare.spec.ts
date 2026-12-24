// Compare tab (story 59): the open model against a file and against earlier states of itself, the tree of
// changes with its filter, fields before and after, views side by side, out of date after an edit,
// two different models, broken files, export. What a comparison finds is tested in Rust
// (crates/archimate-core/tests/compare.rs), the rows in unit/compare-rows.test.mjs.
import fs from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";
import { ANNA, MockServer, peer, presence } from "./collab-mock";

const SCREENS = "test-results/screens";
const FIXTURES = "../tests/fixtures";
const BASIC = `${FIXTURES}/basic.archimate`;

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const panel = (page: Page) => page.locator("#compare");
const views = (page: Page) => page.locator("#compare-views");
const action = (page: Page, name: string) => panel(page).locator(`[data-action="${name}"]`);
const rows = (page: Page) => panel(page).locator(".cmp-row");
const row = (page: Page, name: string | RegExp) => rows(page).filter({ has: page.locator(".cmp-name", { hasText: name }) });
const fields = (page: Page) => panel(page).locator(".cmp-fields tbody tr");
const status = (page: Page) => panel(page).locator(".q-status");
const summary = (page: Page, object: string) => panel(page).locator(`.cmp-kind[data-object="${object}"]`);
const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const openTab = (page: Page) => page.locator('#bottom-tabs [data-tab="compare"]').click();

type Upload = string | { name: string; mimeType: string; buffer: Buffer };

/** Import ▾ Compare with File…, with this file. */
async function compareWith(page: Page, file: Upload, menu = "#import-menu", entry = "Compare with File…") {
  await page.click(menu);
  const chooser = page.waitForEvent("filechooser");
  await page.locator(".menu button", { hasText: entry }).click();
  await (await chooser).setFiles(file);
  await expect(panel(page)).not.toHaveAttribute("aria-busy", "true");
}

const upload = (name: string, text: string) => ({ name, mimeType: "application/xml", buffer: Buffer.from(text) });

/** The sample with changes by text; every replacement must find its place. */
async function changed(...replace: [string | RegExp, string][]): Promise<string> {
  let xml = await fs.readFile(BASIC, "utf8");
  for (const [from, to] of replace) {
    expect(xml.search(from), String(from)).toBeGreaterThan(-1);
    xml = xml.replace(from, to);
  }
  return xml;
}

async function rename(page: Page, from: string, to: string) {
  await node(page, from).first().click();
  await page.locator('#bottom-tabs [data-tab="inspector"]').click();
  const input = page.locator('#inspector [data-field="name"]');
  await input.fill(to);
  await input.press("Enter");
  await expect(node(page, to).first()).toBeVisible();
}

test("a file saved by Archi: summary, tree, fields before and after, swapped", async ({ page }) => {
  await loadSample(page);
  await openTab(page);
  await expect(panel(page).locator(".cmp-intro")).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/59-start.png` });
  await compareWith(page, `${FIXTURES}/expected/properties-edits.archimate`);

  await expect(panel(page).locator(".cmp-side")).toHaveText(["Before: properties-edits.archimate", "Now: basic.archimate (open model)"]);
  await expect(status(page)).toHaveText(/^\d+ differences, \d+ ms$/);
  await expect(summary(page, "element")).toContainText("Elements≠");
  // The tree by folder: the folder has no sign of its own, only its contents do.
  await expect(row(page, /^Business$/).locator(".cmp-sign")).toHaveText("");
  await expect(
    row(page, /^Customer$/)
      .first()
      .locator(".cmp-sign"),
  ).toHaveText("≠");
  await expect(row(page, /^Customer$/).first()).toHaveAttribute("aria-label", /^Element, Changed: Customer \(Documentation, Property/);

  // The fields of the selected object; the long text once, line by line.
  await row(page, /^Customer$/)
    .first()
    .click();
  await expect(fields(page).filter({ hasText: "Documentation" }).locator("del")).toHaveText(["−Buys things.", "−Second line"]);
  await expect(fields(page).filter({ hasText: "Documentation" }).locator("ins")).toHaveCount(2);
  await expect(panel(page).locator('.cmp-fields tr[data-field="property"][data-key="Owner"]').first()).toHaveText("Property OwnerSales(none)");
  // It is selected in the open model as well.
  await expect(page.locator("#tree .item.selected")).toContainText("Customer");
  await expect(page.locator("#canvas .selection")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/59-file.png` });

  // Swapped: what came is gone and the other way round; the selection stays.
  await action(page, "swap").click();
  await expect(panel(page).locator(".cmp-side")).toHaveText(["Before: basic.archimate (open model)", "Now: properties-edits.archimate"]);
  await expect(panel(page).locator('.cmp-fields tr[data-field="property"][data-key="Owner"]').first()).toHaveText("Property Owner(none)Sales");
  await expect(row(page, /^Customer$/).first()).toHaveClass(/selected/);

  // Nothing in the model changed.
  await expect(page.locator("#undo")).toBeDisabled();
  await action(page, "close").click();
  await expect(panel(page).locator(".cmp-intro")).toBeVisible();
  await expect(rows(page)).toHaveCount(0);
});

test("since opened, since the last save and from the history; out of date after an edit", async ({ page }) => {
  await loadSample(page);
  await openTab(page);
  await action(page, "compare-opened").click();
  await expect(panel(page).locator(".cmp-equal")).toHaveText("✓ No differences.");

  await rename(page, "Customer", "Client");
  await openTab(page);
  await expect(panel(page).locator(".outdated")).toContainText("may be out of date");
  await action(page, "again").click();
  await expect(panel(page).locator(".cmp-side").first()).toHaveText("Before: the model as it was opened");
  await expect(panel(page).locator(".outdated")).toHaveCount(0);
  await expect(fields(page)).toHaveText(["NameCustomerClient"]);
  await expect(status(page)).toHaveText(/^1 difference, /);

  // Saved, then changed again: only the last change since then.
  const download = page.waitForEvent("download");
  await page.click("#save");
  await download;
  await rename(page, "Buyer", "Purchaser");
  await openTab(page);
  await action(page, "compare-saved").click();
  await expect(panel(page).locator(".cmp-side").first()).toHaveText("Before: the model as last saved (version 1)");
  await expect(fields(page)).toHaveText(["NameBuyerPurchaser"]);

  // From the History tab: the state after a change, here the first one.
  await node(page, "Client").first().click();
  await page.locator('#bottom-tabs [data-tab="history"]').click();
  await page.screenshot({ path: `${SCREENS}/59-history.png` });
  await page.locator('#history [data-action="compare"]').last().click();
  await expect(panel(page).locator(".cmp-side").first()).toContainText("version 1");
  await expect(rows(page).filter({ has: page.locator(".cmp-sign.changed") })).toHaveCount(1);

  // Undo marks it out of date, too.
  await page.keyboard.press("Control+z");
  await expect(panel(page).locator(".outdated")).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/59-outdated.png` });

  // Another model: nothing of the comparison is left.
  page.on("dialog", (d) => void d.accept());
  await page.locator("#file").setInputFiles(`${FIXTURES}/notation.archimate`);
  await expect(page.locator("#status")).toContainText("Fixture Notation");
  await expect(rows(page)).toHaveCount(0);
  await expect(panel(page).locator(".cmp-intro")).toBeVisible();
});

test("the filter: kinds of change, objects, layout and names", async ({ page }) => {
  await loadSample(page);
  const file = await changed(
    ['name="Grow Revenue"', 'name="Grow Profit"'],
    [/<element xsi:type="archimate:Goal"/, '<element xsi:type="archimate:Driver" name="Old Driver" id="gone1"/><element xsi:type="archimate:Goal"'],
    [/<bounds x="(\d+)"/, '<bounds x="33"'],
    ['key="owner" value="Team A"', 'key="owner" value="Team B"'],
  );
  await compareWith(page, upload("other.archimate", file));
  const chip = (change: string) => panel(page).locator(`.cmp-filter [data-change="${change}"]`);
  const signed = rows(page).filter({ has: page.locator(".cmp-sign:not(.none)") });
  await expect(signed).toHaveCount(4);
  await expect(chip("removed")).toHaveText("− Removed 1");
  await expect(summary(page, "figure")).toContainText("(1 layout only)");
  await page.screenshot({ path: `${SCREENS}/59-filter.png` });

  // Its data is there, although it is not in the open model.
  await row(page, "Old Driver").click();
  await expect(panel(page).locator(".cmp-gone")).toHaveText("Not in the open model.");
  await expect(fields(page)).toHaveText(["FolderMotivation"]);

  await panel(page).locator('[data-field="hide-layout"]').check();
  await expect(signed).toHaveCount(3);
  await expect(chip("moved")).toHaveText("→ Moved 0");
  await chip("removed").click();
  await expect(chip("removed")).toHaveAttribute("aria-pressed", "false");
  await expect(signed).toHaveCount(2);
  await expect(row(page, "Shop App")).toHaveCount(1);
  await panel(page).locator('[data-field="group"]').selectOption("views");
  await expect(panel(page).locator(".cmp-none")).toHaveText("No change matches the filter.");
  await panel(page).locator('[data-field="group"]').selectOption("");
  await chip("removed").click();
  await panel(page).locator('[data-field="text"]').fill("driver");
  await expect(signed).toHaveCount(1);
  await expect(row(page, "Old Driver")).toHaveCount(1);
});

test("a view side by side: marks on both sides, coupled scrolling, back to the list", async ({ page }) => {
  await loadSample(page);
  // Now: Customer moved, a new note and a figure less, an element renamed; the file is the state before.
  await node(page, "Customer").click();
  for (let i = 0; i < 3; i++) await page.keyboard.press("Shift+ArrowDown");
  await rename(page, "Shop App", "Web Shop");
  await node(page, "Order Service").click();
  await page.keyboard.press("Delete");
  await expect(node(page, "Order Service")).toHaveCount(0);
  await compareWith(page, BASIC);
  await row(page, /^Main View$/).click();
  await expect(panel(page).locator(".cmp-detail")).toContainText("changes are in it");
  await action(page, "side-by-side").click();
  await expect(views(page)).toBeVisible();
  await expect(page.locator('.tab[data-kind="compare"]')).toHaveText(/^Compared Views/);
  const side = (name: "before" | "now") => views(page).locator(`[data-side="${name}"]`);
  await expect(views(page).locator(".cmpv-caption")).toHaveText(["Before: basic.archimate", "Now: basic.archimate (open model)"]);
  // The figure that is gone is marked before only; the moved one on both sides.
  await expect(side("before").locator('g.node[data-name="Order Service"]')).toHaveCount(1);
  await expect(side("now").locator('g.node[data-name="Order Service"]')).toHaveCount(0);
  await expect(side("before").locator(".cmp-tag.removed").first()).toBeVisible();
  await expect(side("now").locator(".cmp-tag.removed")).toHaveCount(0);
  await expect(side("before").locator(".cmp-frame.moved")).toHaveCount(1);
  await expect(side("now").locator(".cmp-frame.moved title")).toHaveText("Moved: Customer (Position)");
  // The renamed element: each side shows its own model, and the figure says that its concept changed.
  await expect(side("before").locator('g.node[data-name="Shop App"]')).toHaveCount(1);
  await expect(side("now").locator('g.node[data-name="Web Shop"]')).toHaveCount(1);
  await expect(side("now").locator(".cmp-frame.concept").first()).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/59-side-by-side.png` });

  // From a figure to its change.
  await side("now").locator('g.node[data-name="Customer"]').click();
  await expect(rows(page).locator("xpath=self::*[contains(@class,'selected')]")).toContainText("Customer");
  await expect(fields(page)).toHaveCount(1);
  await expect(fields(page)).toContainText("Position");
  await expect(side("before").locator(".cmp-frame.focus")).toHaveCount(1);

  // Zoomed in both scroll together.
  await views(page).getByRole("button", { name: "Zoom in" }).click();
  await views(page).getByRole("button", { name: "Zoom in" }).click();
  await views(page).getByRole("button", { name: "Zoom in" }).click();
  await side("now").evaluate((e) => e.scrollTo(150, 90));
  await expect.poll(() => side("before").evaluate((e) => [e.scrollLeft, e.scrollTop])).toEqual([150, 90]);
  await views(page).locator('[data-action="fit"]').click();
  await page.screenshot({ path: `${SCREENS}/59-side-by-side-fit.png` });

  // It is to look at only: Delete changes nothing, and the comparison closes its tab.
  await page.keyboard.press("Delete");
  await expect(panel(page).locator(".outdated")).toHaveCount(0);
  await action(page, "close").click();
  await expect(page.locator('.tab[data-kind="compare"]')).toHaveCount(0);
  await expect(page.locator("#canvas svg")).toBeVisible();
});

test("a ZIP file with images: the view before shows the images of its own model", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  const file = `${FIXTURES}/expected/figure-images.archimate`;
  await page.locator("#file").setInputFiles(file);
  await expect(page.locator("#canvas image").first()).toBeAttached();
  await page.locator("#canvas svg g.node").first().click();
  await page.keyboard.press("Shift+ArrowRight");
  await compareWith(page, file);
  await rows(page)
    .filter({ has: page.locator(".cmp-sign.moved") })
    .first()
    .dblclick();
  const sides = views(page).locator(".cmpv-scroll");
  await expect(sides.first().locator("image").first()).toBeAttached();
  const urls = (i: number) =>
    sides
      .nth(i)
      .locator("image")
      .evaluateAll((list) => list.map((e) => e.getAttribute("href")!));
  const [before, now] = [await urls(0), await urls(1)];
  expect(before.length).toBe(now.length);
  expect(before.every((u) => u.startsWith("blob:") && !now.includes(u))).toBe(true);
  // Clip paths have ids of their own on each side.
  const ids = await page.locator("svg clipPath").evaluateAll((list) => list.map((e) => e.id));
  expect(new Set(ids).size).toBe(ids.length);
  await page.screenshot({ path: `${SCREENS}/59-images.png` });
});

test("two different models: said plainly, listed on request", async ({ page }) => {
  await loadSample(page);
  await compareWith(page, `${FIXTURES}/notation.archimate`);
  await expect(panel(page).locator(".unrelated")).toContainText("These are two different models: 0 of their elements, relationships and views are in both");
  await expect(rows(page)).toHaveCount(0);
  await page.screenshot({ path: `${SCREENS}/59-different-models.png` });
  await action(page, "anyway").click();
  await expect(summary(page, "element")).toContainText("+13");
  await expect(rows(page).first()).toBeVisible();
  await expect(action(page, "anyway")).toHaveCount(0);
});

test("a broken file leaves everything as it was", async ({ page }) => {
  await loadSample(page);
  await compareWith(page, `${FIXTURES}/expected/properties-edits.archimate`);
  const before = await status(page).innerText();
  const alert = panel(page).locator('[role="alert"]');
  for (const [name, text, reason] of [
    ["broken.archimate", "<archimate:model", /could not be compared: /],
    ["page.xml", "<html><body>x</body></html>", /not an Archi model/],
    ["deep.archimate", `${"<a>".repeat(300_000)}`, /inside each other/],
    ["empty.archimate", "", /could not be compared/],
    ["zip.archimate", "PK\u0003\u0004 no archive", /bad archive/],
  ] as const) {
    await compareWith(page, upload(name, text));
    await expect(alert).toContainText(reason);
    await expect(alert).toContainText(`“${name}”`);
    await expect(status(page)).toHaveText(before);
    await expect(row(page, /^Customer$/).first()).toBeVisible();
  }
  await page.screenshot({ path: `${SCREENS}/59-broken-file.png` });
  // The model can still be edited.
  await rename(page, "Customer", "Client");
});

test("hostile texts in a file stay texts", async ({ page }) => {
  await loadSample(page);
  const evil = "&quot;&gt;&lt;img src=x onerror=&quot;window.hacked=1&quot;&gt;";
  const file = await changed(
    ['name="Customer"', `name="${evil}"`],
    ["Line one", `&lt;script>window.hacked=1&lt;/script>`],
    [/<child xsi:type="archimate:DiagramObject" /, `<child fillColor="${evil}" lineColor="${evil}" xsi:type="archimate:DiagramObject" `],
    [/<sourceConnection /g, `<sourceConnection lineColor="${evil}" fontColor="${evil}" `],
  );
  await compareWith(page, upload("evil.archimate", file));
  await row(page, /^Customer$/)
    .first()
    .click();
  await expect(fields(page).first()).toContainText("onerror");
  await rows(page)
    .filter({ has: page.locator(".cmp-name.view") })
    .first()
    .dblclick();
  await expect(views(page).locator("[data-side=before] g.node").first()).toBeVisible();
  // Open it, too: the canvas draws the same data.
  page.on("dialog", (d) => void d.accept());
  await page.locator("#file").setInputFiles(upload("evil.archimate", file));
  await expect(page.locator("#canvas g.node").first()).toBeVisible();
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
  await expect(page.locator('img[src="x"], image[src="x"]')).toHaveCount(0);
});

test("the changes as a CSV file; formulas are texts there", async ({ page }) => {
  await loadSample(page);
  await rename(page, "Customer", "=1+1");
  await compareWith(page, BASIC);
  const download = page.waitForEvent("download");
  await action(page, "export").click();
  const file = await download;
  expect(file.suggestedFilename()).toBe("basic-comparison.csv");
  const csv = await fs.readFile(await file.path(), "utf8");
  const [head, line] = csv.replace(/^﻿/, "").split(/\r?\n/);
  expect(head).toMatch(/^"?Change"?,"?Object"?,"?Type"?,"?Name"?,"?Id"?,"?Folder"?,"?View"?,"?Field"?,"?Before"?,"?Now"?$/);
  expect(line).toContain("Business Actor");
  expect(line).toContain("Customer");
  expect(line).not.toMatch(/(^|,)"?=1/);
});

test("keyboard: through the tree, folders closed and opened, Enter shows the view", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  await page.keyboard.press("Shift+ArrowDown");
  await rename(page, "Buyer", "Purchaser");
  await openTab(page);
  await action(page, "compare-opened").click();
  await expect(rows(page).first()).toBeVisible();
  const tree = panel(page).locator('[role="tree"]');
  await tree.focus();
  await page.keyboard.press("Home");
  const count = await rows(page).count();
  await expect(rows(page).first()).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowLeft");
  await expect(rows(page).first()).toHaveAttribute("aria-expanded", "false");
  await expect(rows(page)).toHaveCount(count - 1);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(rows(page).nth(1)).toHaveClass(/selected/);
  await expect(tree).toHaveAttribute("aria-activedescendant", "cmp-row-1");
  // Keys in the list do nothing to the figure selected on the view.
  await page.keyboard.press("Delete");
  await expect(node(page, "Purchaser")).toHaveCount(1);
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await expect(views(page)).toBeVisible();
  await expect(views(page).locator(".cmp-frame.focus").first()).toBeVisible();
});

test("a long comparison draws only the rows that are shown", async ({ page }) => {
  await loadSample(page);
  const many = Array.from({ length: 5000 }, (_, i) => `<element xsi:type="archimate:Goal" name="Goal ${i}" id="g${i}"/>`).join("");
  await compareWith(page, upload("many.archimate", await changed([/<element xsi:type="archimate:Goal"/, `${many}<element xsi:type="archimate:Goal"`])));
  await expect(status(page)).toHaveText(/^5,000 differences/);
  expect(await rows(page).count()).toBeLessThan(400);
  await panel(page).locator('[role="tree"]').focus();
  await page.keyboard.press("End");
  await expect(row(page, /^Goal 4999$/)).toBeVisible();
  expect(await rows(page).count()).toBeLessThan(600);
});

test("a viewer of a shared model can compare", async ({ page }) => {
  const server = new MockServer(page, { you: peer("s-me", "u-vera", "Vera", "#2563eb", "viewer"), peers: [{ peer: ANNA, presence: presence({}) }] });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await openTab(page);
  await expect(action(page, "compare-saved")).toBeHidden();
  await action(page, "compare-opened").click();
  await expect(panel(page).locator(".cmp-side").first()).toHaveText(/^Before: the oldest state kept \(version \d+\)$/);
  await expect(panel(page).locator(".cmp-equal")).toBeVisible();
  await compareWith(page, `${FIXTURES}/expected/properties-edits.archimate`);
  await expect(row(page, /^Customer$/).first()).toBeVisible();
});

test("narrow window and German", async ({ page }) => {
  await loadSample(page);
  await page.setViewportSize({ width: 700, height: 900 });
  await compareWith(page, `${FIXTURES}/expected/structure.archimate`);
  await expect(rows(page).first()).toBeVisible();
  await rows(page)
    .filter({ has: page.locator(".cmp-sign:not(.none)") })
    .first()
    .click();
  const box = async (name: string) => (await panel(page).locator(name).boundingBox())!;
  const [list, detail, all] = [await box(".cmp-list"), await box(".cmp-detail"), (await panel(page).boundingBox())!];
  expect(detail.y).toBeGreaterThanOrEqual(list.y + list.height);
  expect(detail.x + detail.width).toBeLessThanOrEqual(all.x + all.width);
  // The tab scrolls, not the page and not to the side.
  expect(await page.evaluate(() => document.documentElement.scrollHeight - innerHeight)).toBeLessThanOrEqual(0);
  expect(await panel(page).evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
  await page.screenshot({ path: `${SCREENS}/59-narrow.png` });

  await page.setViewportSize({ width: 1400, height: 1100 });
  await page.locator("#language").selectOption("de");
  await expect(page.locator('#bottom-tabs [data-tab="compare"]')).toHaveText("Vergleichen");
  await compareWith(page, `${FIXTURES}/expected/structure.archimate`, "#import-menu", "Mit Datei vergleichen…");
  await expect(panel(page).locator(".cmp-side").first()).toHaveText("Vorher: structure.archimate");
  await rows(page)
    .filter({ has: page.locator(".cmp-sign.moved") })
    .first()
    .click();
  await expect(fields(page).first()).toContainText("Ordner");
  await page.screenshot({ path: `${SCREENS}/59-german.png` });
});
