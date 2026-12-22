// Model structure in the UI: new folders, views and elements from the tree's "New" menu, moving
// by drag and drop, deleting views and folders, notes, groups and plain connections. The core
// side is oracle-tested in crates/archimate-core/tests/structure_oracle.rs.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const folderRow = (page: Page, name: string) => page.locator("#tree summary", { hasText: new RegExp(`^${name} \\(\\d+\\)$`) });
const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });

async function treeMenu(page: Page, row: ReturnType<Page["locator"]>, ...path: string[]) {
  await row.click({ button: "right" });
  for (const [i, label] of path.entries()) {
    // Submenu items read "New ▸" for screen readers.
    const item = page.locator(`.menu[data-level="${i}"]`).getByRole("menuitem", { name: new RegExp(`^${label}( ▸)?$`) });
    if (i < path.length - 1) await item.hover();
    else await item.click();
  }
}

test("new folder, view and element from the tree; move by drag and drop", async ({ page }) => {
  await loadSample(page);
  await treeMenu(page, folderRow(page, "Business"), "New", "Folder");
  await expect(folderRow(page, "New Folder")).toHaveCount(1);
  // The new folder is shown in the inspector to be named.
  await page.locator('#inspector [data-field="name"]').fill("Actors");
  await page.locator('#inspector [data-field="name"]').press("Enter");
  await expect(folderRow(page, "Actors")).toHaveCount(1);

  await treeMenu(page, folderRow(page, "Actors"), "New", "Business Actor");
  await expect(page.locator("#status")).toContainText("14 elements");
  await expect(folderRow(page, "Actors")).toHaveText("Actors (1)");

  // Drag Customer into the folder.
  await treeItem(page, "Customer").dragTo(folderRow(page, "Actors"));
  await expect(folderRow(page, "Actors")).toHaveText("Actors (2)");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Move (Ctrl+Z)");

  // Into another top-level folder is refused.
  await treeItem(page, "Customer").dragTo(folderRow(page, "Motivation"));
  await expect(folderRow(page, "Actors")).toHaveText("Actors (2)");

  await treeMenu(page, folderRow(page, "Views"), "New", "ArchiMate View");
  await expect(page.locator("#status")).toContainText("3 views");
  await expect(page.locator("#tree .item.view.active")).toHaveText("New View");
  await page.screenshot({ path: `${SCREENS}/40-tree-new.png` });
});

test("delete a view and a folder with its content, undo restores both", async ({ page }) => {
  await loadSample(page);
  // Archi's question before a tree delete (tree.spec.ts tests it).
  const yes = () => page.locator("dialog.delete-dialog").getByRole("button", { name: "Yes" }).click();
  await treeItem(page, "Second View").click({ button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Delete/ })
    .click();
  await yes();
  await expect(page.locator("#status")).toContainText("1 views");
  await expect(page.locator("#status")).toContainText("13 elements");

  // New objects open in editing (story 94); Enter keeps the default name.
  const keepName = async () => {
    await expect(page.locator(".inline-edit")).toBeFocused();
    await page.keyboard.press("Enter");
  };
  await treeMenu(page, folderRow(page, "Motivation"), "New", "Folder");
  await keepName();
  await treeMenu(page, folderRow(page, "New Folder"), "New", "Goal");
  await keepName();
  await expect(page.locator("#status")).toContainText("14 elements");
  await folderRow(page, "New Folder").click({ button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Delete/ })
    .click();
  await yes();
  await expect(page.locator("#status")).toContainText("13 elements");
  await expect(folderRow(page, "New Folder")).toHaveCount(0);
  // Top-level folders can't be deleted.
  await folderRow(page, "Business").click({ button: "right" });
  await expect(page.locator(".menu").getByRole("menuitem", { name: /^Delete/ })).toBeDisabled();
  await page.keyboard.press("Escape");

  for (let i = 0; i < 4; i++) await page.keyboard.press("Control+z");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships, 2 views");
});

test("notes and groups from the palette, note text, plain connection from a note", async ({ page }) => {
  await loadSample(page);
  const svg = (await page.locator("#canvas svg").boundingBox())!;
  await page.click('#palette .palette-item[data-kind="Group"]');
  await page.mouse.click(svg.x + 860, svg.y + 560);
  await expect(page.locator('svg g.node[data-name="Group"]')).toHaveCount(1);

  await page.click('#palette .palette-item[data-kind="Note"]');
  await page.mouse.click(svg.x + 860, svg.y + 60);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Note (Ctrl+Z)");
  const text = page.locator('#inspector [data-field="text"]');
  await text.fill("Remember the\nprice list");
  await text.press("Control+Enter");
  await expect(page.locator('svg g.node[data-name^="Remember the"]')).toHaveCount(1);

  // Connect tool: note -> element gives a plain line, no relationship.
  await page.click("#tool-connect");
  await page.locator('svg g.node[data-name^="Remember the"]').click();
  await page.locator('svg g.node[data-name="Place Order"]').click();
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo New Connection (Ctrl+Z)");
  await expect(page.locator("#status")).toContainText("9 relationships");
  await page.keyboard.press("Escape");
  await page.screenshot({ path: `${SCREENS}/41-note-group.png` });

  // Saved like Archi: Group with name and left alignment, plain line without xsi:type.
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const xml = await (await import("node:fs/promises")).readFile(await download.path(), "utf8");
  expect(xml).toMatch(/<child xsi:type="archimate:Group" [^>]*name="Group" textAlignment="1">/);
  expect(xml).toMatch(/<sourceConnection id="id-[0-9a-f]{32}" source="id-[0-9a-f]{32}" target="id-[0-9a-f]{32}"\/>/);
  expect(xml).toContain("<content>Remember the\nprice list</content>");
});

test("a model with images (Archi's ZIP archive) opens, shows the images and saves as an archive", async ({ page }) => {
  const path = await import("node:path");
  const { fileURLToPath } = await import("node:url");
  const fixture = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/expected/specializations.archimate");
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", fixture);
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  // Shop App (specialization image), Order Service (own image), and the image object.
  await expect(page.locator("svg .figure-image image")).toHaveCount(2);
  await expect(page.locator('svg g.node image[preserveAspectRatio="none"]')).toHaveCount(1);
  await page.locator("#canvas svg").screenshot({ path: "test-results/screens/42-images.png" });

  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const bytes = await (await import("node:fs/promises")).readFile(await download.path());
  expect(bytes.subarray(0, 4).toString("latin1")).toBe("PK\x03\x04");
});
