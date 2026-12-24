// SQL in the Query tab (story 28): loaded with the first query, a join, a mistake in its place,
// stopping, what a change to the model does, exports. The tables, the errors and the limits are
// tested in unit/sql.test.mjs, what the tab does for both languages in query.spec.ts.
import fs from "node:fs/promises";
import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";
import { ANNA, MockServer, peer, presence } from "./collab-mock";
import { unzip } from "./unzip";

const SCREENS = "test-results/screens";
const CUSTOMER = "id-50a15649314e4be7a303cc1c540020ab";

const panel = (page: Page) => page.locator("#query");
const field = (page: Page) => panel(page).locator("textarea");
const status = (page: Page) => panel(page).locator(".q-status");
const rows = (page: Page) => panel(page).locator('.q-row[role="row"]:not(.q-columns)');
const cells = (page: Page) => rows(page).first().locator('[role="cell"]');
const action = (page: Page, name: string) => panel(page).locator(`[data-action="${name}"]`);
const language = (page: Page) => panel(page).locator('[data-field="language"]');
const outdated = (page: Page) => panel(page).locator(".q-note.outdated");
const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements");
  await openSql(page);
}

async function openSql(page: Page) {
  await page.locator('#bottom-tabs [data-tab="query"]').click();
  await language(page).selectOption("sql");
}

async function run(page: Page, query: string) {
  await field(page).fill(query);
  await field(page).press("Control+Enter");
  await expect(panel(page)).not.toHaveAttribute("aria-busy", "true", { timeout: 20_000 });
}

/** Never ends by itself. */
const ENDLESS = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n";

test("SQL is loaded with the first query; a join, and from its ids to the model", async ({ page }) => {
  const loaded: string[] = [];
  page.on("request", (r) => loaded.push(r.url()));
  await loadSample(page);
  await expect(panel(page).locator(".q-help")).toContainText("view_connections");
  await page.screenshot({ path: `${SCREENS}/28-sql-help.png` });
  const engine = () => loaded.filter((url) => /sqlite3/.test(url)).length;
  expect(engine()).toBe(0);

  await run(
    page,
    `SELECT e.id, e.name, r.type, r.id AS relation, t.name AS target, e.views
FROM elements e
JOIN relations r ON r.source = e.id
JOIN elements t ON t.id = r.target
WHERE e.type LIKE 'Business%'
ORDER BY e.name, r.type`,
  );
  await expect(status(page)).toHaveText(/^4 rows, \d+ ms$/);
  expect(engine()).toBe(1);
  await expect(panel(page).locator('[role="columnheader"]')).toHaveText(["id", "name", "type", "relation", "target", "views"]);
  await expect(cells(page).nth(1)).toHaveText("Buyer");
  await expect(cells(page).nth(5)).toHaveText("1");
  await page.screenshot({ path: `${SCREENS}/28-sql-join.png` });

  // The id leads to the element, in the inspector, the tree and on the view.
  await rows(page).nth(1).locator("button").first().click();
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Customer");
  await expect(treeItem(page, "Customer")).toHaveClass(/selected/);
  await action(page, "select-on-view").click();
  await expect(status(page)).toHaveText("7 of 7 concepts are on this view");
  await page.screenshot({ path: `${SCREENS}/28-sql-selected.png` });

  // A view's id opens the view. The next query uses the tables that are there.
  await run(page, "SELECT id FROM views WHERE name = 'Second View'");
  await rows(page).first().locator("button").click();
  await expect(page.locator(".editor-tab.active, .pane-tab.active, [role=tab].active", { hasText: "Second View" }).first()).toBeVisible();
  expect(engine()).toBe(1);
});

test("each language keeps its text, its saved queries and its result", async ({ page }) => {
  await loadSample(page);
  await run(page, "SELECT 'from SQL' AS answer");
  await action(page, "save").click();
  await page.locator("dialog input[name=query-name]").fill("One");
  await page.locator("dialog input[name=query-name]").press("Enter");
  const saved = panel(page).locator('select[data-field="saved"]');
  await expect(saved.locator("option:checked")).toHaveText("One");

  await language(page).selectOption("graph");
  await expect(field(page)).toHaveValue("");
  await expect(rows(page)).toHaveCount(0);
  await expect(saved).toBeDisabled();
  await run(page, "MATCH (n:Goal) RETURN n");
  await expect(rows(page)).toHaveText(["Grow Revenue"]);
  await language(page).selectOption("sql");
  await expect(field(page)).toHaveValue("SELECT 'from SQL' AS answer");
  await expect(rows(page)).toHaveText(["from SQL"]);

  await page.reload();
  await expect(page.locator("#status")).toHaveText(/^(Ready\.|Restored basic\.archimate)$/);
  await page.locator('#bottom-tabs [data-tab="query"]').click();
  await expect(language(page)).toHaveValue("sql");
  await expect(saved.locator("option:checked")).toHaveText("One");
  // The help puts names at the cursor, and examples in the place of the text.
  await field(page).fill("SELECT  FROM ");
  await action(page, "name")
    .filter({ hasText: /^elements$/ })
    .click();
  await expect(field(page)).toHaveValue("SELECT  FROM elements");
  await panel(page).getByRole("button", { name: "Elements per type" }).click();
  await expect(field(page)).toHaveValue(/GROUP BY type/);

  // The analysis writes graph patterns.
  await treeItem(page, "Buyer").click();
  await page.locator('#bottom-tabs [data-tab="analysis"]').click();
  await page.locator("#analysis").getByRole("button", { name: "Edit as Query" }).click();
  await expect(language(page)).toHaveValue("graph");
  await expect(field(page)).toHaveValue(/MATCH/);
});

test("a mistake in its place, one click to correct it, and only reading", async ({ page }) => {
  await loadSample(page);
  const error = panel(page).getByRole("alert");
  await run(page, "SELECT id, name\nFROM elements e\nWHERE e.typ = 'Goal'");
  await expect(error).toContainText("Unknown name · Line 3, column 9");
  await expect(error).toContainText("no such column: e.typ");
  await expect(error.locator("mark")).toHaveText("typ");
  await page.screenshot({ path: `${SCREENS}/28-sql-error.png` });
  await action(page, "fix").click();
  await expect(field(page)).toHaveValue("SELECT id, name\nFROM elements e\nWHERE e.type = 'Goal'");
  await expect(rows(page)).toHaveCount(1);

  await run(page, "SELECT name FROM elements WHERE (type =");
  await expect(error).toContainText("Not a complete query · Line 1, column 40");
  await run(page, "DROP TABLE elements");
  await expect(error).toContainText("Queries only read the model");
  await expect(error.locator("pre")).toHaveCount(0);
  await run(page, "SELECT zeroblob(2000000000)");
  await expect(error).toContainText("Too much for one query");
  await run(page, "SELECT count(*) FROM elements");
  await expect(rows(page)).toHaveText(["14"]);
});

test("a long query runs beside the page and can be stopped; then the next one works", async ({ page }) => {
  await loadSample(page);
  await run(page, "SELECT 'before' AS answer");
  await expect(action(page, "stop")).toBeHidden();
  await field(page).fill(ENDLESS);
  await field(page).press("Control+Enter");
  await expect(status(page)).toHaveText("Running…");
  await expect(action(page, "stop")).toBeVisible();
  // The page goes on: a view opens, an element is renamed.
  await treeItem(page, "Customer").click();
  await expect(page.locator("#inspector .insp-head strong")).toHaveText("Customer");
  await page.screenshot({ path: `${SCREENS}/28-sql-running.png` });
  await action(page, "stop").click();
  await expect(status(page)).toHaveText("Stopped");
  await expect(action(page, "stop")).toBeHidden();
  await expect(action(page, "run")).toBeEnabled();
  await expect(rows(page)).toHaveText(["before"]);
  await run(page, "SELECT count(*) FROM relations");
  await expect(rows(page)).toHaveText(["9"]);

  // Another model ends what runs, and so does the other language.
  await field(page).fill(ENDLESS);
  await field(page).press("Control+Enter");
  await expect(status(page)).toHaveText("Running…");
  await page.click("#sample");
  await expect(panel(page)).not.toHaveAttribute("aria-busy", "true");
  await expect(rows(page)).toHaveCount(0);
  await expect(status(page)).toHaveText("");
  await field(page).press("Control+Enter");
  await expect(status(page)).toHaveText("Running…");
  await language(page).selectOption("graph");
  await run(page, "RETURN 1 AS one");
  await expect(rows(page)).toHaveText(["1"]);
});

test("after a change the result is marked, and the next query sees the new model", async ({ page }) => {
  await loadSample(page);
  const query = `SELECT id, name FROM elements WHERE id = '${CUSTOMER}'`;
  await run(page, query);
  await expect(rows(page).first()).toContainText("Customer");
  await expect(outdated(page)).toHaveCount(0);
  await treeItem(page, "Customer").click();
  await page.keyboard.press("Delete");
  await page.locator("dialog.delete-dialog .primary").click();
  await expect(page.locator("#status")).toContainText("12 elements");
  await expect(outdated(page)).toBeVisible();
  await expect(rows(page)).toHaveCount(1);
  await rows(page).first().locator("button").click();
  await expect(status(page)).toHaveText("“Customer” is no longer in the model");
  await page.screenshot({ path: `${SCREENS}/28-sql-outdated.png` });
  await action(page, "again").click();
  await expect(status(page)).toHaveText(/^Nothing found/);
  await expect(outdated(page)).toHaveCount(0);
  await page.click("#undo");
  await run(page, query);
  await expect(rows(page)).toHaveCount(1);
});

test("a change by someone else while a query runs marks its result", async ({ page }) => {
  const server = new MockServer(page, { you: peer("s-me", "u-vera", "Vera", "#2563eb", "viewer"), peers: [{ peer: ANNA, presence: presence({}) }] });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await openSql(page);
  // Long enough for the change to come in between.
  await field(page).fill(
    `WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n LIMIT 1000000) SELECT name, (SELECT count(*) FROM n) AS n FROM elements WHERE id = '${CUSTOMER}'`,
  );
  await field(page).press("Control+Enter");
  await expect(status(page)).toHaveText("Running…");
  server.send({
    type: "applied",
    applied: {
      version: 4,
      tx: "tx-anna",
      author: ANNA.user,
      time: Date.now(),
      label: "Rename",
      ops: [{ op: "setName", id: CUSTOMER, name: "Customer (Anna)" }],
    },
  });
  await expect(rows(page)).toHaveCount(1, { timeout: 30_000 });
  await expect(cells(page).first()).toHaveText("Customer");
  await expect(outdated(page)).toBeVisible();
  await action(page, "again").click();
  await expect(cells(page).first()).toHaveText("Customer (Anna)", { timeout: 30_000 });
  await expect(outdated(page)).toHaveCount(0);
  expect(server.of("submit")).toHaveLength(0);
});

test("the result as CSV and as an Excel workbook", async ({ page }) => {
  await loadSample(page);
  await run(page, "SELECT '=1+1' AS formula, 1.5 AS number, id FROM elements WHERE name = 'Customer'");
  const [csv] = await Promise.all([page.waitForEvent("download"), action(page, "export").click()]);
  expect(csv.suggestedFilename()).toBe("basic-query.csv");
  expect(await fs.readFile(await csv.path(), "utf8")).toBe(`"formula","number","id"\r\n" =1+1","1.5","${CUSTOMER}"`);
  const [xlsx] = await Promise.all([page.waitForEvent("download"), action(page, "export-excel").click()]);
  expect(xlsx.suggestedFilename()).toBe("basic-query.xlsx");
  const files = unzip(await fs.readFile(await xlsx.path()));
  const sheet = files.get("xl/worksheets/sheet1.xml")!.toString();
  // A text, not a formula; a number as a number.
  expect(sheet).toContain('<c r="A2" t="inlineStr"><is><t>=1+1</t></is></c><c r="B2"><v>1.5</v></c>');
  expect(files.get("xl/workbook.xml")!.toString()).toContain('name="query"');
});

test("names from the model stay text", async ({ page }) => {
  await loadSample(page);
  const hostile = `<img src=x onerror="window.__hit = 1">'; DROP TABLE elements; --`;
  const escaped = hostile.replace(/</g, "&lt;").replace(/"/g, "&quot;");
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<archimate:model xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:archimate="http://www.archimatetool.com/archimate" name="Hostile" id="m" version="5.0.0">
<folder name="Motivation" id="fm" type="motivation"><element xsi:type="archimate:Goal" name="${escaped}" id="&lt;b>g1&lt;/b>"/></folder>
<folder name="Relations" id="fr" type="relations"/><folder name="Views" id="fv" type="diagrams"/></archimate:model>`;
  await page.setInputFiles("#file", { name: "hostile.archimate", mimeType: "text/xml", buffer: Buffer.from(xml) });
  await expect(page.locator("#status")).toContainText("Hostile — 1 element");
  await run(page, `SELECT id, name, name AS "<img src=x>" FROM elements WHERE type = 'Goal'`);
  await expect(cells(page)).toHaveText(["<b>g1</b>", hostile, hostile]);
  await expect(panel(page).locator('[role="columnheader"]').last()).toHaveText("<img src=x>");
  await run(page, `SELECT "<img src=x onerror=alert(1)>" FROM elements`);
  await expect(panel(page).getByRole("alert")).toContainText("<img src=x onerror=alert(1)>");
  await expect(panel(page).locator("img, b")).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { __hit?: number }).__hit)).toBeUndefined();
});

test("without the server SQL says that it could not be loaded, and works again later", async ({ page }) => {
  await loadSample(page);
  // The worker first: once it was loaded, the browser may keep it.
  for (const file of [/assets\/sql-worker/, /sqlite3.*\.wasm/]) {
    await page.route(file, (route) => route.abort());
    await run(page, "SELECT 1 AS one");
    await expect(panel(page).getByRole("alert")).toContainText("SQL could not be loaded");
    await page.unroute(file);
  }
  await run(page, "SELECT 1 AS one");
  await expect(rows(page)).toHaveText(["1"]);
});

test("runs from a subfolder of a static web server, as the release ZIP does", async ({ page }) => {
  const dist = fileURLToPath(new URL("../dist/", import.meta.url));
  const types: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm" };
  const server = createServer((request, response) => {
    const name = /^\/tools\/beam-web\/([\w./-]*)$/.exec(new URL(request.url!, "http://x").pathname)?.[1];
    fs.readFile(path.join(dist, name || "index.html")).then(
      (content) => response.writeHead(200, { "content-type": types[path.extname(name || "index.html")] ?? "text/plain" }).end(content),
      () => response.writeHead(404).end(),
    );
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const { port } = server.address() as { port: number };
    await page.goto(`http://127.0.0.1:${port}/tools/beam-web/`);
    await page.click("#sample");
    await expect(page.locator("#status")).toContainText("13 elements");
    await openSql(page);
    await run(page, "SELECT count(*) FROM elements");
    await expect(rows(page)).toHaveText(["14"]);
  } finally {
    server.closeAllConnections();
    server.close();
  }
});

test("a tab 400 pixels wide, and the German UI", async ({ page }) => {
  await page.setViewportSize({ width: 890, height: 900 });
  await page.addInitScript(() => localStorage.setItem("beam.lang", "de"));
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Bereit.");
  await page.click("#sample");
  await page.getByRole("tab", { name: "Abfrage" }).click();
  await language(page).selectOption("sql");
  await expect(panel(page).locator(".q-help")).toContainText("Tabellen und Spalten");
  await page.screenshot({ path: `${SCREENS}/28-sql-narrow-help-de.png` });
  await run(page, "SELECT id, nam FROM elements");
  await expect(panel(page).getByRole("alert")).toContainText("Unbekannter Name · Zeile 1, Spalte 12");
  await page.screenshot({ path: `${SCREENS}/28-sql-narrow-error-de.png` });
  await panel(page).getByRole("button", { name: "In „name“ ändern und ausführen" }).click();
  await expect(status(page)).toHaveText(/^14 Zeilen, \d+ ms$/);
  await page.screenshot({ path: `${SCREENS}/28-sql-narrow-de.png` });
  await field(page).fill(ENDLESS);
  await field(page).press("Control+Enter");
  await expect(action(page, "stop")).toBeVisible();
  // The query above its result, nothing cut off at the side.
  const box = async (name: string) => (await panel(page).locator(name).boundingBox())!;
  expect((await box(".q-main")).y).toBeGreaterThanOrEqual((await box(".q-side")).y + (await box(".q-side")).height);
  const outside = await panel(page).evaluate((tab) =>
    [...tab.querySelectorAll<HTMLElement>(".q-bar > *, .q-head button, .q-text, .q-table")]
      .filter((e) => e.offsetParent)
      .filter((e) => e.getBoundingClientRect().right > tab.getBoundingClientRect().right)
      .map((e) => e.className || e.textContent),
  );
  expect(outside).toEqual([]);
  await action(page, "stop").click();
  await expect(status(page)).toHaveText("Angehalten");
});
