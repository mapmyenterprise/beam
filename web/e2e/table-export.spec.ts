// CSV and Excel export through the UI: Archi's three CSV files (byte for byte as Archi writes
// them) as one ZIP, as separate downloads or into a folder; Beam's extra tables; an Excel
// workbook; a part of the model; export profiles in Settings. The tables are tested in Rust
// (crates/archimate-core/tests/tables.rs, exchange_csv.rs).
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";
import { unzip } from "./unzip";

const SCREENS = "test-results/screens";
const ARCHI_CSV = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/exchange/basic-csv");
const ARCHI_FILES = ["elements.csv", "relations.csv", "properties.csv"];

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

async function exportDialog(page: Page, label: "Model to CSV…" | "Model to Excel…") {
  await page.click("#export-menu");
  await page.locator(".menu").getByRole("menuitem", { name: label }).click();
  const dlg = page.locator("dialog.table-export-dialog");
  await expect(dlg).toBeVisible();
  return dlg;
}

async function download(page: Page, click: () => Promise<void>) {
  const [d] = await Promise.all([page.waitForEvent("download"), click()]);
  return { name: d.suggestedFilename(), data: await fs.readFile(await d.path()) };
}

test("Model to CSV: Archi's three files in one ZIP, byte-identical to Archi's export", async ({ page }) => {
  await loadSample(page);
  const dlg = await exportDialog(page, "Model to CSV…");
  await expect(dlg.locator("select[name=profile]")).toHaveValue("archi-csv");
  await expect(dlg.locator("select[name=delivery]")).toHaveValue("zip");
  await page.screenshot({ path: `${SCREENS}/20-csv-export-dialog.png` });
  const zip = await download(page, () => dlg.getByRole("button", { name: "Export" }).click());
  expect(zip.name).toBe("basic-csv.zip");
  const files = unzip(zip.data);
  expect([...files.keys()]).toEqual(ARCHI_FILES);
  for (const name of ARCHI_FILES) expect(files.get(name)!.equals(await fs.readFile(path.join(ARCHI_CSV, name))), name).toBe(true);
});

test("separate downloads are byte-identical too, and the choice is remembered", async ({ page }) => {
  await loadSample(page);
  let dlg = await exportDialog(page, "Model to CSV…");
  await dlg.locator("select[name=delivery]").selectOption("files");
  const downloads: Promise<import("@playwright/test").Download>[] = [];
  page.on("download", (d) => downloads.push(Promise.resolve(d)));
  await dlg.getByRole("button", { name: "Export" }).click();
  await expect.poll(() => downloads.length).toBe(3);
  for (const d of await Promise.all(downloads)) {
    const name = d.suggestedFilename();
    expect((await fs.readFile(await d.path())).equals(await fs.readFile(path.join(ARCHI_CSV, name))), name).toBe(true);
  }
  dlg = await exportDialog(page, "Model to CSV…");
  await expect(dlg.locator("select[name=delivery]")).toHaveValue("files");
});

test("into a folder: the files are written there", async ({ page }) => {
  // The browser's folder picker, answered with a folder that keeps what is written.
  await page.addInitScript(() => {
    const written: Record<string, number[]> = {};
    Object.assign(window, {
      __written: written,
      showDirectoryPicker: async () => ({
        name: "exports",
        getFileHandle: async (name: string) => ({
          createWritable: async () => {
            const parts: number[] = [];
            return { write: async (d: Uint8Array) => parts.push(...d), close: async () => void (written[name] = parts) };
          },
        }),
      }),
    });
  });
  await loadSample(page);
  const dlg = await exportDialog(page, "Model to CSV…");
  await dlg.locator("select[name=delivery]").selectOption("folder");
  await dlg.getByRole("button", { name: "Export" }).click();
  await expect(page.locator("#status")).toHaveText("Wrote 3 files to folder 'exports'.");
  const written = await page.evaluate(() => (window as unknown as { __written: Record<string, number[]> }).__written);
  expect(Object.keys(written)).toEqual(ARCHI_FILES);
  for (const name of ARCHI_FILES) expect(Buffer.from(written[name]).equals(await fs.readFile(path.join(ARCHI_CSV, name))), name).toBe(true);
});

test("Model to Excel: one workbook with a sheet per table", async ({ page }) => {
  await loadSample(page);
  const dlg = await exportDialog(page, "Model to Excel…");
  await expect(dlg.locator("select[name=profile]")).toHaveValue("excel");
  await expect(dlg.locator("select[name=delivery]")).toBeHidden();
  const xlsx = await download(page, () => dlg.getByRole("button", { name: "Export" }).click());
  expect(xlsx.name).toBe("basic.xlsx");
  const parts = unzip(xlsx.data);
  const workbook = parts.get("xl/workbook.xml")!.toString("utf8");
  const sheets = [...workbook.matchAll(/<sheet name="([^"]+)"/g)].map((m) => m[1]);
  expect(sheets).toEqual(["elements", "relations", "properties", "views", "view_objects", "view_connections", "folders"]);
  const elements = parts.get("xl/worksheets/sheet1.xml")!.toString("utf8");
  expect(elements).toContain("<t>Customer</t>");
  expect(elements).toContain("<t>Business</t>"); // the Folder column
});

test("export from the model tree: a view with what it shows", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item.view", { hasText: "Second View" }).click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Export to CSV…" }).click();
  const dlg = page.locator("dialog.table-export-dialog");
  await expect(dlg.getByLabel("Only 'Second View' (view)")).toBeChecked();
  await dlg.locator("select[name=profile]").selectOption("all-csv");
  await expect(dlg.getByLabel("Add relationships between exported elements")).toBeChecked();
  await page.screenshot({ path: `${SCREENS}/76-table-export-scope.png` });
  const zip = await download(page, () => dlg.getByRole("button", { name: "Export" }).click());
  const files = unzip(zip.data);
  expect([...files.keys()]).toEqual([
    "elements.csv",
    "relations.csv",
    "properties.csv",
    "views.csv",
    "view_objects.csv",
    "view_connections.csv",
    "folders.csv",
  ]);
  const elements = files.get("elements.csv")!.toString("utf8").split("\r\n");
  expect(elements).toHaveLength(3); // header, Sales, Grow Revenue; no model row
  expect(elements[1]).toContain('"Sales"');
  expect(elements[2]).toContain('"Grow Revenue"');
  expect(files.get("relations.csv")!.toString("utf8")).toContain('"InfluenceRelationship"');
  expect(files.get("views.csv")!.toString("utf8").split("\r\n")).toHaveLength(2);
});

test("Settings: an export profile with chosen tables, columns and header texts", async ({ page }) => {
  await loadSample(page);
  await page.click("#settings");
  const settings = page.locator("dialog.settings-dialog");
  await settings.locator("nav").getByRole("button", { name: "Export" }).click();
  await settings.getByRole("button", { name: "New", exact: true }).click();
  await settings.locator("input[name=profile-name]").fill("Element list");
  await settings.locator("input[name=profile-name]").press("Tab");
  for (const table of ["relations", "properties", "views", "view_objects", "view_connections", "folders"])
    await settings.locator(`input[name=table-${table}]`).uncheck();
  const elements = settings.locator(".table-choice[data-table=elements]");
  await elements.locator("summary").click();
  for (const column of ["ID", "Documentation", "Specialization", "Views"])
    await elements.locator(`.column[data-column="${column}"] input[type=checkbox]`).uncheck();
  // Name first, with its own header text.
  await elements.locator('.column[data-column="Name"]').getByRole("button", { name: "↑" }).click();
  await elements.locator('.column[data-column="Name"] input:not([type])').fill("Element");
  await elements.locator('.column[data-column="Name"] input:not([type])').press("Tab");
  await settings.locator("select[name=delimiter]").selectOption(";");
  await page.screenshot({ path: `${SCREENS}/77-settings-export-profile.png` });
  await settings.getByRole("button", { name: "Close" }).click();

  // Kept in the browser (the reload opens the model again from its working copy, backlog 52).
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored basic.archimate");
  const dlg = await exportDialog(page, "Model to CSV…");
  await dlg.locator("select[name=profile]").selectOption({ label: "Element list" });
  await expect(dlg.locator("p.summary")).toHaveText("CSV · Semicolon (;) · UTF-8: elements (3)");
  const zip = await download(page, () => dlg.getByRole("button", { name: "Export" }).click());
  const files = unzip(zip.data);
  expect([...files.keys()]).toEqual(["elements.csv"]);
  const rows = files.get("elements.csv")!.toString("utf8").split("\r\n");
  expect(rows[0]).toBe('"Element";"Type";"Folder"');
  expect(rows).toContain('"Customer";"BusinessActor";"Business"');
});

test("export profiles are shared as a file with a format version", async ({ page }, info) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#settings");
  const settings = page.locator("dialog.settings-dialog");
  await settings.locator("nav").getByRole("button", { name: "Export" }).click();
  await settings.getByRole("button", { name: "Duplicate" }).click(); // copy of "Archi CSV"
  await expect(settings.locator("input[name=profile-name]")).toHaveValue("Archi CSV (copy)");
  const saved = await download(page, () => settings.getByRole("button", { name: "Save to File…" }).click());
  expect(saved.name).toBe("beam-export-profiles.json");
  const file = JSON.parse(saved.data.toString("utf8"));
  expect(file.beamFormat).toBe(1);
  expect(file.kind).toBe("beam-export-profiles");
  expect(file.profiles.map((p: { name: string }) => p.name)).toEqual(["Archi CSV (copy)"]); // unchanged built-ins left out

  // Delete it, then load it back.
  await settings.getByRole("button", { name: "Delete" }).click();
  await expect(settings.locator("select[name=profile] option")).toHaveCount(3);
  const json = info.outputPath("profiles.json");
  await fs.writeFile(json, saved.data);
  await withFile(page, json, () => settings.getByRole("button", { name: "Load from File…" }).click());
  await expect(settings.locator("input[name=profile-name]")).toHaveValue("Archi CSV (copy)");

  // A file from a newer Beam is refused.
  const newer = info.outputPath("newer.json");
  await fs.writeFile(newer, JSON.stringify({ ...file, beamFormat: 2 }));
  await withFile(page, newer, () => settings.getByRole("button", { name: "Load from File…" }).click());
  await expect(page.locator("dialog.error-dialog")).toContainText("written by a newer Beam (format 2)");
});

async function withFile(page: Page, file: string, action: () => Promise<void>) {
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), action()]);
  await chooser.setFiles(file);
}
