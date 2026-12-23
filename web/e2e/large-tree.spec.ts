// The model tree of a large model (story 54): folders are filled when they are opened, and only the
// rows near the shown part are in the page. Everything that works on rows has to work on those
// that are not there: scrolling, reveal, ranges, keys, rename, undo, search, Find/Replace.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const N = 3000;
const actor = (i: number) => `Actor ${String(i).padStart(4, "0")}`;

/** N actors in one folder (stored backwards), a relationship from each to the next, one view with the first two. */
function largeModel(): string {
  const ids = Array.from({ length: N }, (_, i) => i);
  const actors = [...ids].reverse().map((i) => `<element xsi:type="archimate:BusinessActor" name="${actor(i)}" id="a${i}"/>`);
  const relations = ids
    .slice(1)
    .map((i) => `<element xsi:type="archimate:AssociationRelationship" ${i === 1500 ? 'name="Special" ' : ""}id="r${i}" source="a${i - 1}" target="a${i}"/>`);
  const figure = (i: number) =>
    `<child xsi:type="archimate:DiagramObject" id="f${i}" archimateElement="a${i}"><bounds x="${40 + i * 200}" y="40" width="120" height="55"/></child>`;
  return `<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="Large" id="m" version="5.0.0">
<folder name="Strategy" id="fs" type="strategy"/>
<folder name="Business" id="fb" type="business"><folder name="Kept apart" id="fk"/>${actors.join("\n")}</folder>
<folder name="Relations" id="fr" type="relations">${relations.join("\n")}</folder>
<folder name="Views" id="fv" type="diagrams"><element xsi:type="archimate:ArchimateDiagramModel" name="Main" id="v">${figure(0)}${figure(1)}</element></folder>
</archimate:model>`;
}

async function open(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", { name: "large.archimate", mimeType: "application/xml", buffer: Buffer.from(largeModel()) });
  await expect(page.locator("#status")).toContainText(`Large — ${N} elements, ${N - 1} relationships, 1 views`);
}

const row = (page: Page, id: string) => page.locator(`#tree .item[data-id="${id}"]`);
const folder = (page: Page, id: string) => page.locator(`#tree summary[data-id="${id}"]`);
const selected = (page: Page) => page.locator("#tree .selected");
const drawn = (page: Page) => page.locator("#tree .item").count();
const nameField = (page: Page) => page.locator('#inspector [data-field="name"]');

test("a large folder opens with only the shown rows in the page, sorted, and scrolls to its end", async ({ page }) => {
  await open(page);
  // Large folders start closed; the views show, the open one marked.
  await expect(folder(page, "fb")).toHaveText(`Business (${N + 1})`);
  await expect(row(page, "a0")).toHaveCount(0);
  await expect(page.locator("#tree .item.view.active")).toHaveText("Main");

  await folder(page, "fb").click();
  await expect(row(page, "a0")).toBeVisible();
  expect(await drawn(page)).toBeLessThan(400);
  await expect(page.locator('#tree details[data-id="fb"] .item .name').first()).toHaveText(actor(0));
  // As in a small model: icon, tooltip, unused concepts in italics.
  await expect(row(page, "a0").locator("svg.icon")).toHaveCount(1);
  await expect(row(page, "a0")).not.toHaveClass(/unused/);
  await expect(row(page, "a7")).toHaveClass(/unused/);
  await page.screenshot({ path: `${SCREENS}/54-large-folder.png` });

  // The scroll bar covers all rows: the middle and the end show the right ones.
  const height = await row(page, "a0").evaluate((e) => e.getBoundingClientRect().height);
  const scrollTo = (i: number) => page.locator("#tree").evaluate((e, top) => (e.scrollTop = top), i * height);
  await scrollTo(1500);
  await expect(row(page, "a1510")).toBeInViewport();
  await scrollTo(1e6);
  await expect(row(page, `a${N - 1}`)).toBeInViewport();
  await expect(folder(page, "fv")).toBeInViewport();
  // Rows far away left the page again after a long way.
  for (let i = 0; i < N; i += 60) await scrollTo(i);
  expect(await drawn(page)).toBeLessThan(2500);
  await scrollTo(0);
  await expect(row(page, "a0")).toBeInViewport();
});

test("reveal, Shift range and keys reach rows that are not in the page", async ({ page }) => {
  await open(page);
  // "Select in Model Tree" opens the folder and shows the row.
  await page.locator('#canvas g.node[data-id="f1"]').click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Select in Model Tree" }).click();
  await expect(row(page, "a1")).toBeInViewport();
  await expect(selected(page)).toHaveText([actor(1)]);

  // Shift+End: from here to the last row shown; End alone: the last row.
  await page.locator("#tree").press("End");
  await expect(selected(page)).toHaveText(["Main"]);
  await page.keyboard.press("Home");
  await expect(selected(page)).toHaveText(["Large"]);

  // A range across thousands of rows, whose middle was never in the page.
  await row(page, "a1").click();
  await folder(page, "fr").evaluate((e) => e.scrollIntoView());
  await row(page, `a${N - 1}`).click({ modifiers: ["Shift"], button: "left" });
  await row(page, `a${N - 1}`).click({ button: "right" });
  await expect(page.locator(".menu .title")).toHaveText(`${N - 1} selected`);
  await page.keyboard.press("Escape");
  // Rows scrolled to later show that they are selected.
  const height = await row(page, `a${N - 1}`).evaluate((e) => e.getBoundingClientRect().height);
  await page.locator("#tree").evaluate((e, top) => (e.scrollTop = top), 1500 * height);
  await expect(row(page, "a1510")).toBeInViewport();
  await expect(row(page, "a1510")).toHaveClass(/selected/);

  // Up from the last row, and through the folder's end.
  await row(page, `a${N - 1}`).evaluate((e) => e.scrollIntoView());
  await row(page, `a${N - 1}`).click();
  await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText([`Relations (${N - 1})`]);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Shift+ArrowUp");
  await expect(selected(page)).toHaveText([actor(N - 2), actor(N - 1)]);
  await page.keyboard.press("ArrowLeft");
  await expect(selected(page)).toHaveText([`Business (${N + 1})`]);
  await expect(folder(page, "fb")).toBeInViewport();
  // Ctrl+A takes every row shown: the model, four folders and one in Business, the actors, the view.
  await page.keyboard.press("Control+a");
  await folder(page, "fb").click({ button: "right" });
  await expect(page.locator(".menu .title")).toHaveText(`${N + 7} selected`);
});

test("a change draws only its rows: rename, the ends of relationships, undo, delete, move", async ({ page }) => {
  await open(page);
  await folder(page, "fr").click();
  await expect(row(page, "r1")).toHaveText(`Association relation (${actor(0)} - ${actor(1)})`);
  await folder(page, "fb").click();
  // A mark on a row that has nothing to do with the changes: it must survive them.
  await row(page, "a5").evaluate((e) => (e.dataset.probe = "1"));

  // Rename in place: the row moves to its new place, the relationships at both sides follow.
  await row(page, "a1").click();
  await page.keyboard.press("F2");
  await page.locator(".inline-edit").fill("Zoe");
  await page.keyboard.press("Enter");
  await expect(nameField(page)).toHaveValue("Zoe");
  await expect(page.locator('#canvas g.node[data-name="Zoe"]')).toHaveCount(1);
  await expect(row(page, "a1")).toHaveCount(0); // now at the end, out of sight
  await expect(row(page, "a5")).toHaveAttribute("data-probe", "1");
  await folder(page, "fr").evaluate((e) => e.scrollIntoView());
  await expect(row(page, "a1")).toBeVisible();
  await expect(row(page, "a1")).toHaveClass(/selected/);
  await expect(row(page, "r1")).toHaveText(`Association relation (${actor(0)} - Zoe)`);
  await expect(row(page, "r2")).toHaveText(`Association relation (Zoe - ${actor(2)})`);
  await page.locator("#tree").evaluate((e) => (e.scrollTop = 0));

  await page.keyboard.press("Control+z");
  await expect(row(page, "a1")).toHaveText(actor(1));
  await expect(row(page, "a1").locator("xpath=following-sibling::div[1]")).toHaveText(actor(2));

  // Delete with its relationships, and undo: counts and rows of both folders.
  await row(page, "a5").click();
  await page.keyboard.press("Delete");
  await page.locator("dialog.delete-dialog").getByRole("button", { name: "Yes" }).click();
  await expect(folder(page, "fb")).toHaveText(`Business (${N})`);
  await expect(folder(page, "fr")).toHaveText(`Relations (${N - 3})`);
  await expect(selected(page)).toHaveText([actor(4)]);
  await expect(row(page, "a5")).toHaveCount(0);
  await page.keyboard.press("Control+z");
  await expect(row(page, "a5")).toHaveText(actor(5));
  await expect(folder(page, "fr")).toHaveText(`Relations (${N - 1})`);

  // Drag onto a folder: the rows go there, in tree order.
  await row(page, "a8").click();
  await row(page, "a6").click({ modifiers: ["Control"] });
  await row(page, "a6").dragTo(folder(page, "fk"));
  await expect(folder(page, "fk")).toHaveText("Kept apart (2)");
  await expect(folder(page, "fb")).toHaveText(`Business (${N - 1})`);
  await expect(page.locator('#tree details[data-id="fk"] .item')).toHaveText([actor(6), actor(8)]);
});

test("Expand All, search and Find/Replace with thousands of rows", async ({ page }) => {
  await open(page);
  await page.click("#tree-expand");
  await expect(page.locator("#tree details[data-id]:not([open])")).toHaveCount(0);
  await expect(row(page, "a0")).toBeVisible();
  expect(await drawn(page)).toBeLessThan(400);
  await page.click("#tree-collapse");
  await expect(row(page, "a0")).toBeHidden();

  // The head counts all hits; the rows are drawn as they are scrolled to; keys reach the last one.
  await page.fill("#search", "actor");
  await expect(page.locator("#results .results-head")).toHaveText(`${N} results`);
  expect(await page.locator("#results .item").count()).toBeLessThan(400);
  await page.locator("#results .item").first().click();
  await page.keyboard.press("End");
  await expect(page.locator("#results .selected")).toBeInViewport();
  await expect(nameField(page)).toHaveValue(actor(0)); // the model's order: stored backwards
  await page.locator("#search").press("Escape");

  // Find goes on in the tree's order; Find All selects every match.
  await page.locator("#tree .item.model").click();
  await page.keyboard.press("Control+h");
  const dlg = page.locator("dialog.find-replace");
  await dlg.locator('[name="find"]').fill("Actor 29");
  await expect(dlg.locator(".find-status")).toHaveText("100 matches");
  await page.keyboard.press("Enter");
  await expect(row(page, "a2900")).toBeInViewport();
  await page.keyboard.press("Enter");
  await expect(selected(page)).toHaveText([actor(2901)]);
  await dlg.getByRole("button", { name: "Find All" }).click();
  await row(page, "a2900").click({ button: "right" });
  await expect(page.locator(".menu .title")).toHaveText("100 selected");
});

test("a viewpoint greys rows that are drawn later too", async ({ page }) => {
  await open(page);
  await page.locator("#tree .item.view").click();
  await page.locator('#inspector [data-field="viewpoint"]').selectOption("motivation");
  await folder(page, "fb").click();
  await expect(row(page, "a0")).toHaveClass(/vp-greyed/);
  await page.locator("#tree").evaluate((e) => (e.scrollTop = e.scrollHeight / 2));
  await expect(page.locator("#tree .row-chunk .item.vp-greyed").first()).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect(page.locator("#tree .vp-greyed")).toHaveCount(0);
});
