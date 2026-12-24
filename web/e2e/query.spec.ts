// Query tab (story 23.2): running, the place of a mistake, the table, from the result to the model,
// saved queries, and the query of a depth analysis (27). What the language means is tested in Rust
// (crates/archimate-core/tests/graph_query.rs), the panel's logic in unit/query-text.test.mjs.
import fs from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";
import { ANNA, MockServer, peer, presence } from "./collab-mock";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
  await openTab(page);
}

const openTab = (page: Page) => page.locator('#bottom-tabs [data-tab="query"]').click();
const panel = (page: Page) => page.locator("#query");
const field = (page: Page) => panel(page).locator("textarea");
const status = (page: Page) => panel(page).locator(".q-status");
const rows = (page: Page) => panel(page).locator('.q-row[role="row"]:not(.q-columns)');
const action = (page: Page, name: string) => panel(page).locator(`[data-action="${name}"]`);
const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
const texts = (page: Page, column: number) => rows(page).locator(`> :nth-child(${column})`).allInnerTexts();

async function run(page: Page, query: string) {
  await field(page).fill(query);
  await field(page).press("Control+Enter");
  await expect(panel(page)).not.toHaveAttribute("aria-busy", "true");
}

/** A model with `n` goals called "Goal 0", …; every tenth has a property. */
function manyGoals(n: number): string {
  const goal = (i: number) => `<element xsi:type="archimate:Goal" name="Goal ${i}" id="g${i}">${i % 10 ? "" : `<property key="Cost" value="${i}"/>`}</element>`;
  return `<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="Many" id="m" version="5.0.0">
<folder name="Motivation" id="fm" type="motivation">${Array.from({ length: n }, (_, i) => goal(i)).join("")}</folder>
<folder name="Relations" id="fr" type="relations"/><folder name="Views" id="fv" type="diagrams"/></archimate:model>`;
}

test("ask, get a table, and go from it to the model", async ({ page }) => {
  await loadSample(page);
  // Before the first query: the help.
  await expect(panel(page).locator(".q-help")).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/232-query-help.png` });

  await run(
    page,
    `MATCH (a:BusinessRole)-[r]-(b)
RETURN a, r, b, a.documentation AS text, [a, 1, "x"] AS list, 7 / 2.0 AS number, true AS yes
ORDER BY r.name`,
  );
  await expect(status(page)).toHaveText(/^2 rows, \d+ ms$/);
  await expect(panel(page).locator('[role="columnheader"]')).toHaveText(["a", "r", "b", "text", "list", "number", "yes"]);
  await expect(rows(page)).toHaveCount(2);
  const first = rows(page).first().locator('[role="cell"]');
  await expect(first.nth(0).locator("svg.icon")).toHaveCount(1);
  await expect(first.nth(1)).toHaveText('Assignment "performs"');
  await expect(first.nth(3)).toHaveText("null");
  await expect(first.nth(4)).toHaveText("Buyer, 1, x");
  await expect(first.nth(5)).toHaveText("3.5");
  await expect(first.nth(6)).toHaveText("true");
  await page.screenshot({ path: `${SCREENS}/232-query-result.png` });

  // A concept: selected in the inspector, the tree and on the view.
  await first.nth(2).locator("button").click();
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Place Order");
  await expect(treeItem(page, "Place Order")).toHaveClass(/selected/);
  await expect(page.locator("#canvas .selection")).toHaveCount(1);
  // The tab stays, with its result.
  await expect(rows(page)).toHaveCount(2);

  // Everything of the result on the view: three elements and two relationships.
  await action(page, "select-on-view").click();
  await expect(status(page)).toHaveText("5 of 5 concepts are on this view");
  await expect(page.locator("#hint")).not.toHaveText(/error/i);
  await page.screenshot({ path: `${SCREENS}/232-query-selected.png` });
});

test("paths, views and IN_VIEW steps in the table; a view opens", async ({ page }) => {
  await loadSample(page);
  await run(page, "MATCH p = shortestPath((a:BusinessActor)-[*]-(b:ApplicationComponent)) RETURN p, length(p) AS steps");
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page).first()).toContainText("Customer");
  await expect(rows(page).first()).toContainText("Shop App");
  await expect(rows(page).first().locator(".q-step")).toHaveCount(4);
  await page.screenshot({ path: `${SCREENS}/232-query-path.png` });

  await run(page, "MATCH (e:BusinessActor)-[i:IN_VIEW]->(v:View) RETURN i, collect(v) AS views, [] AS none");
  await expect(rows(page).first().locator('[role="cell"]')).toHaveText(["Customer on Main View", "Main View", "(empty list)"]);

  await run(page, `MATCH (v:View) WHERE v.name = "Second View" RETURN v`);
  await rows(page).first().getByRole("button", { name: "Second View" }).click();
  await expect(page.locator(".editor-tab.active, .pane-tab.active, [role=tab].active", { hasText: "Second View" }).first()).toBeVisible();
});

test("a mistake is shown in its place, and the suggestion is one click", async ({ page }) => {
  await loadSample(page);
  await run(page, "MATCH (n:Element)\nWHERE n.nam = 'Buyer'\nRETURN n");
  const error = panel(page).getByRole("alert");
  await expect(error).toContainText("Unknown name · Line 2, column 9");
  await expect(error.locator("mark")).toHaveText("nam");
  await expect(error.locator("pre")).toHaveText("WHERE n.nam = 'Buyer'");
  await expect(field(page)).toHaveAttribute("aria-invalid", "true");
  await page.screenshot({ path: `${SCREENS}/232-query-error.png` });
  // The place in the field itself.
  await action(page, "show-error").click();
  expect(await field(page).evaluate((f: HTMLTextAreaElement) => f.value.slice(f.selectionStart, f.selectionEnd))).toBe("nam");

  await action(page, "fix").click();
  await expect(field(page)).toHaveValue("MATCH (n:Element)\nWHERE n.name = 'Buyer'\nRETURN n");
  await expect(error).toBeHidden();
  await expect(rows(page)).toHaveCount(1);

  // At the end of the text there is nothing to mark but the place; typing takes the error away.
  await run(page, "MATCH (n:Element)");
  await expect(error).toContainText("Line 1, column 18");
  await expect(error.locator("mark.empty")).toBeVisible();
  await field(page).pressSequentially(" ");
  await expect(error).toBeHidden();

  // Too much work: an error, not a frozen page.
  await run(page, "MATCH (a), (b), (c), (d), (e), (f) RETURN count(*)");
  await expect(error).toContainText("Too much for one query", { timeout: 20_000 });
  await expect(action(page, "run")).toBeEnabled();
  await run(page, "CREATE (n:Goal)");
  await expect(error).toContainText("Queries only read the model");
});

test("typing is the field's own: no shortcuts, its own undo, Ctrl+C in the table", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await loadSample(page);
  await page.locator('#canvas g.node[data-name="Buyer"]').click();
  await field(page).click();
  await field(page).pressSequentially("abc ");
  await field(page).press("Delete");
  await field(page).press("Control+a");
  await field(page).press("Backspace");
  await expect(page.locator("#status")).toContainText("13 elements");
  await expect(page.locator("#undo")).toBeDisabled();
  // An example replaces the text; Ctrl+Z in the field brings the old one back.
  await field(page).fill("RETURN 1 AS mine");
  await panel(page).getByRole("button", { name: "Elements that are on no view" }).click();
  await expect(field(page)).toHaveValue(/IN_VIEW/);
  await field(page).press("Control+z");
  await expect(field(page)).toHaveValue("RETURN 1 AS mine");
  await expect(page.locator("#undo")).toBeDisabled();

  // Space presses a button here.
  await action(page, "run").press("Space");
  await expect(rows(page)).toHaveCount(1);
  // Marked text of the table is copied, not the figures selected on the view.
  await run(page, 'RETURN "to be copied" AS text');
  await rows(page).first().locator(".q-long").dblclick();
  await panel(page).locator(".q-table").focus();
  await page.evaluate(() => getSelection()!.selectAllChildren(document.querySelector("#query .q-long")!));
  await page.keyboard.press("Control+c");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("to be copied");
});

test("sorting by a click, and the table as CSV and on the clipboard", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await loadSample(page);
  await run(page, `MATCH (n:BusinessLayer) RETURN n.name AS name, size(n.name) AS size, "=1+1" AS formula ORDER BY size`);
  const inOrder = await texts(page, 2);
  const names = await texts(page, 1);
  const header = (name: string) => panel(page).locator('[role="columnheader"]', { hasText: name });
  await header("size").getByRole("button").click();
  await expect(header("size")).toHaveAttribute("aria-sort", "ascending");
  await header("size").getByRole("button").click();
  await expect(header("size")).toHaveAttribute("aria-sort", "descending");
  expect(await texts(page, 2)).toEqual([...inOrder].sort((a, b) => Number(b) - Number(a)));

  // The file has the rows as they are shown, and a guard against formulas.
  const [download] = await Promise.all([page.waitForEvent("download"), action(page, "export").click()]);
  expect(download.suggestedFilename()).toBe("basic-query.csv");
  const csv = await fs.readFile(await download.path(), "utf8");
  const lines = csv.split("\r\n");
  expect(lines[0]).toBe('"name","size","formula"');
  expect(lines).toHaveLength(names.length + 1);
  expect(lines[1]).toBe(`"${(await texts(page, 1))[0]}","${(await texts(page, 2))[0]}"," =1+1"`);
  await action(page, "copy").click();
  await expect(status(page)).toHaveText(`${names.length} rows copied`);
  expect((await page.evaluate(() => navigator.clipboard.readText())).split(/\r?\n/)[0]).toBe('"name"\t"size"\t"formula"');

  // The third click: the order of the query.
  await header("size").getByRole("button").click();
  await expect(header("size")).toHaveAttribute("aria-sort", "none");
  expect(await texts(page, 1)).toEqual(names);
});

test("saved queries: save, replace, rename, delete; text and queries survive a reload", async ({ page }) => {
  await loadSample(page);
  const list = panel(page).locator('select[data-field="saved"]');
  const name = page.locator("dialog input[name=query-name]");
  const save = async (as: string) => {
    await action(page, "save").click();
    await name.fill(as);
    await name.press("Enter");
  };
  await expect(list).toBeDisabled();
  await field(page).fill("RETURN 1 AS one");
  await save("One");
  await expect(list.locator("option:checked")).toHaveText("One");
  await field(page).fill("RETURN 2 AS two");
  // Another text than the saved one.
  await expect(list).toHaveValue("");
  await expect(action(page, "rename")).toBeHidden();
  await save("Two <b>");
  await expect(list.locator("option")).toHaveText(["(saved queries)", "One", "Two <b>"]);

  // A name that is taken: asked first.
  await save("One");
  await expect(page.locator("dialog")).toContainText("There is already a query “One”. Replace it?");
  await page.locator("dialog").getByRole("button", { name: "Cancel" }).click();
  await list.selectOption({ label: "One" });
  await expect(field(page)).toHaveValue("RETURN 1 AS one");
  // Changing and saving under its own name replaces it.
  await field(page).fill("RETURN 11 AS one");
  await action(page, "save").click();
  await expect(name).toHaveValue("One");
  await name.press("Enter");
  await expect(page.locator("dialog")).toHaveCount(0);
  await action(page, "rename").click();
  await name.fill("Eleven");
  await page.locator("dialog").getByRole("button", { name: "Save" }).click();
  await expect(list.locator("option:checked")).toHaveText("Eleven");

  await field(page).fill("RETURN 3 AS unsaved");
  await page.reload();
  await expect(page.locator("#status")).toHaveText(/^(Ready\.|Restored basic\.archimate)$/);
  await openTab(page);
  await expect(field(page)).toHaveValue("RETURN 3 AS unsaved");
  await list.selectOption({ label: "Eleven" });
  await expect(field(page)).toHaveValue("RETURN 11 AS one");
  await action(page, "delete").click();
  await page.locator("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(list.locator("option")).toHaveText(["(saved queries)", "Two <b>"]);
  await expect(field(page)).toHaveValue("RETURN 11 AS one");
});

test("after a change the result is marked, not fetched again; what is gone says so", async ({ page }) => {
  await loadSample(page);
  await run(page, "MATCH (n:Goal) RETURN n");
  await expect(rows(page)).toHaveCount(1);
  const outdated = panel(page).locator(".q-note.outdated");
  await expect(outdated).toHaveCount(0);
  await rows(page).first().locator("button").click();
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Grow Revenue");
  await treeItem(page, "Grow Revenue").click();
  await page.keyboard.press("Delete");
  await page.locator("dialog.delete-dialog .primary").click();
  await expect(page.locator("#status")).toContainText("12 elements");
  await expect(outdated).toBeVisible();
  await expect(rows(page)).toHaveCount(1);
  await rows(page).first().locator("button").click();
  await expect(status(page)).toHaveText("“Grow Revenue” is no longer in the model");
  await action(page, "select-on-view").click();
  await expect(status(page)).toHaveText("0 of 1 concepts are on this view");
  await page.screenshot({ path: `${SCREENS}/232-query-outdated.png` });
  await action(page, "again").click();
  await expect(status(page)).toHaveText(/^Nothing found/);
  await expect(outdated).toHaveCount(0);

  // Undo is a change, too. Another model starts without a result, and keeps the query.
  await run(page, "MATCH (n:BusinessActor) RETURN n");
  await page.click("#undo");
  await expect(outdated).toBeVisible();
  await page.click("#sample");
  await expect(rows(page)).toHaveCount(0);
  await expect(field(page)).toHaveValue("MATCH (n:BusinessActor) RETURN n");
});

test("a long result: only the rows near the shown part are in the page, and a cut one says so", async ({ page }) => {
  await loadSample(page);
  await page.setInputFiles("#file", { name: "many.archimate", mimeType: "text/xml", buffer: Buffer.from(manyGoals(10_500)) });
  await expect(page.locator("#status")).toContainText("10500 elements");
  await run(page, `MATCH (g:Goal) RETURN g, g.prop["Cost"] AS cost`);
  await expect(status(page)).toHaveText(/^10,000 rows, /);
  await expect(panel(page).locator(".q-note.truncated")).toHaveText("Only the first 10,000 rows are shown, there are more. Add conditions, or count them.");
  await expect(panel(page).locator('[role="table"]')).toHaveAttribute("aria-rowcount", "10001");
  expect(await rows(page).count()).toBeLessThan(400);
  await panel(page)
    .locator(".q-table")
    .evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(rows(page).last()).toContainText("Goal 9999");
  await expect(rows(page).last()).toHaveAttribute("aria-rowindex", "10001");
  expect(await rows(page).count()).toBeLessThan(600);
  await page.screenshot({ path: `${SCREENS}/232-query-truncated.png` });
  // No value last, numbers in texts by their value.
  await panel(page).locator('[role="columnheader"]', { hasText: "cost" }).getByRole("button").click();
  await panel(page).locator('[role="columnheader"]', { hasText: "cost" }).getByRole("button").click();
  await expect(rows(page).first()).toContainText("Goal 9990");

  // Many entries in one cell.
  await run(page, "MATCH (g:Goal) RETURN collect(g) AS goals");
  await expect(rows(page).locator(".q-object")).toHaveCount(20);
  await expect(action(page, "more")).toHaveText("… 10,480 more");
});

test("the elements of a result in the Visualiser", async ({ page }) => {
  await loadSample(page);
  await run(page, "MATCH (a:BusinessRole)-[r]->(b) RETURN r");
  await action(page, "visualise").click();
  const vis = page.locator("#visualiser");
  await expect(vis.locator("svg g.node")).toHaveCount(2);
  await expect(vis.locator(".vis-status")).toHaveText("Query Result · Elements: 2 · Relationships: 1");
  await expect(vis.locator("select[name=mode] option:checked")).toHaveText("Query Result");
  await page.screenshot({ path: `${SCREENS}/232-query-visualiser.png` });
  // Hiding works on every element: there is no centre.
  await vis.locator('svg g.node[data-name="Buyer"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Hide", exact: true }).click();
  await expect(vis.locator("svg g.node")).toHaveCount(1);
  await vis.locator('[data-action="show-hidden"]').click();
  // Selecting elsewhere does not take the graph away; "Around Selection" goes back to one element.
  await treeItem(page, "Customer").click();
  await expect(vis.locator("svg g.node")).toHaveCount(2);
  await vis.locator("select[name=mode]").selectOption("selection");
  await expect(vis.locator(".vis-status")).toContainText("Customer · ");
  await vis.locator("select[name=mode]").selectOption({ label: "Query Result" });
  await expect(vis.locator("svg g.node")).toHaveCount(2);
  // A new view with it, through the same command as any graph.
  await vis.locator('[data-action="generate"]').click();
  await page.locator("dialog").getByRole("button", { name: "Generate" }).click();
  await expect(page.locator("#status")).toContainText("3 views");
  await expect(page.locator("#canvas svg g.node")).toHaveCount(2);
});

test("a depth analysis as a query finds the same concepts", async ({ page }) => {
  await loadSample(page);
  await treeItem(page, "Buyer").click();
  const analysis = page.locator("#analysis");
  const compare = async (excerpt: string) => {
    await page.locator('#bottom-tabs [data-tab="analysis"]').click();
    const found = (await analysis.locator(".an-list .an-concept").allInnerTexts()).sort();
    expect(found.length).toBeGreaterThan(0);
    await analysis.getByRole("button", { name: "Edit as Query" }).click();
    await expect(field(page)).toBeFocused();
    await expect(field(page)).toHaveValue(new RegExp(excerpt));
    await field(page).press("Control+Enter");
    await expect(status(page)).toHaveText(/ rows?, /);
    expect((await texts(page, 1)).sort()).toEqual(found);
    // The settings of the analysis are kept, not the ones of the row clicked last.
    await page.locator('#bottom-tabs [data-tab="analysis"]').click();
  };
  await compare("Up to 2 steps from Buyer\nMATCH p = shortestPath");
  await analysis.locator('select[data-field="direction"]').selectOption("out");
  await compare("\\*1\\.\\.2\\]->");
  await analysis.locator('select[data-field="direction"]').selectOption("both");
  await analysis.locator('select[data-field="depth"]').selectOption("3");
  await analysis.locator('details[data-field="exclude"] summary').click();
  await analysis.locator('details[data-field="exclude"]').getByLabel("Application Service").check();
  await compare("NOT n1:ApplicationService");
  await openTab(page);
  await page.screenshot({ path: `${SCREENS}/232-query-from-analysis.png` });
});

test("names from the model stay text, and long ones fit", async ({ page }) => {
  await loadSample(page);
  const hostile = `<img src=x onerror="window.__hit = 1">`;
  const long = "Customer relationship management platform for retail and wholesale ".repeat(3);
  const xml = manyGoals(3).replace("Goal 0", hostile.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;")).replace("Goal 1", long);
  await page.setInputFiles("#file", { name: "hostile.archimate", mimeType: "text/xml", buffer: Buffer.from(xml) });
  await expect(page.locator("#status")).toContainText("Many — 3 elements");
  await run(page, `MATCH (g) RETURN g, g.name AS name, [g] AS list, g.id AS id, "a${"b".repeat(200)}" AS word`);
  await expect(rows(page).first().locator('[role="cell"]').nth(1)).toHaveText(hostile);
  await expect(panel(page).locator("img")).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { __hit?: number }).__hit)).toBeUndefined();
  await page.screenshot({ path: `${SCREENS}/232-query-long-names.png` });
});

test("a narrow window, and the German UI", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 800 });
  await page.addInitScript(() => localStorage.setItem("beam.lang", "de"));
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Bereit.");
  await page.click("#sample");
  await page.getByRole("tab", { name: "Abfrage" }).click();
  await page.screenshot({ path: `${SCREENS}/232-query-narrow-help-de.png` });
  await run(page, "MATCH (n:Elemnt)\nRETURN n, n.type AS typ");
  await expect(panel(page).getByRole("alert")).toContainText("Unbekannter Name · Zeile 1, Spalte 10");
  await page.screenshot({ path: `${SCREENS}/232-query-narrow-error-de.png` });
  await panel(page).getByRole("button", { name: "In „Element“ ändern und ausführen" }).click();
  await expect(status(page)).toHaveText(/^13 Zeilen, \d+ ms$/);
  await page.screenshot({ path: `${SCREENS}/232-query-narrow-de.png` });
  // Every tab and every button of the panel is inside the window.
  const outside = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("#bottom-tabs button, #query .q-bar *, #query .q-actions button")]
      .filter((e) => e.offsetParent && e.tagName !== "OPTION")
      .filter((e) => e.getBoundingClientRect().right > document.querySelector("#workspace")!.getBoundingClientRect().right + 1)
      .map((e) => e.textContent),
  );
  expect(outside).toEqual([]);
});

test("a viewer of a shared model asks and selects; what others change marks the result", async ({ page }) => {
  const server = new MockServer(page, { you: peer("s-me", "u-vera", "Vera", "#2563eb", "viewer"), peers: [{ peer: ANNA, presence: presence({}) }] });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await openTab(page);
  await run(page, "MATCH (n:BusinessActor) RETURN n");
  await rows(page).first().locator("button").click();
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Customer");
  server.send({
    type: "applied",
    applied: {
      version: 4,
      tx: "tx-anna",
      author: ANNA.user,
      time: Date.now(),
      label: "Rename",
      ops: [{ op: "setName", id: "id-50a15649314e4be7a303cc1c540020ab", name: "Customer (Anna)" }],
    },
  });
  await expect(panel(page).locator(".q-note.outdated")).toBeVisible();
  await action(page, "again").click();
  await expect(panel(page).locator(".q-note.outdated")).toHaveCount(0);
  await expect(rows(page)).toHaveText(["Customer (Anna)"]);
  expect(server.of("submit")).toHaveLength(0);
});
