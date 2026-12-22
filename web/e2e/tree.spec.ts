// The model tree like Archi's (stories 93, 102, 103): Delete acts on the model, order and labels,
// several selected rows, cut and paste, keys. The core commands are oracle-tested in
// crates/archimate-core/tests/tree_oracle.rs.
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
const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const status = (page: Page) => page.locator("#status");
const deleteDialog = (page: Page) => page.locator("dialog.delete-dialog");

test("Delete in the tree deletes from the model after Archi's question; on the canvas it deletes from the view", async ({ page }) => {
  await loadSample(page);
  const figures = await page.locator("#canvas g.node").count();

  // Customer is on the open Main View: the question names the view.
  await treeItem(page, "Customer").click();
  await page.keyboard.press("Delete");
  await expect(deleteDialog(page)).toBeVisible();
  await expect(deleteDialog(page)).toContainText("One or more of the elements you have selected is referenced in one or more Views.");
  await expect(deleteDialog(page).locator("li")).toHaveText(["Main View"]);
  await page.screenshot({ path: `${SCREENS}/93-tree-delete-question.png` });
  await deleteDialog(page).getByRole("button", { name: "No" }).click();
  await expect(status(page)).toContainText("13 elements, 9 relationships, 2 views");

  await page.keyboard.press("Delete");
  await deleteDialog(page).getByRole("button", { name: "Yes" }).click();
  // Customer and its assignment to Buyer leave the model; only Customer's figure leaves the view.
  await expect(status(page)).toContainText("12 elements, 8 relationships, 2 views");
  await expect(page.locator("#canvas g.node")).toHaveCount(figures - 1);
  await expect(node(page, "Customer")).toHaveCount(0);
  await expect(treeItem(page, "Customer")).toHaveCount(0);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Delete (Ctrl+Z)");

  // One undo step brings everything back.
  await page.keyboard.press("Control+z");
  await expect(status(page)).toContainText("13 elements, 9 relationships, 2 views");
  await expect(page.locator("#canvas g.node")).toHaveCount(figures);

  // On the canvas, Delete still means "from view".
  await node(page, "Customer").click();
  await page.keyboard.press("Delete");
  await expect(node(page, "Customer")).toHaveCount(0);
  await expect(status(page)).toContainText("13 elements, 9 relationships, 2 views");
});

test("Delete in the tree: a concept on no view, a view and a folder; top-level folders stay", async ({ page }) => {
  await loadSample(page);
  // A view: Archi asks without naming views (nothing refers to it).
  await treeItem(page, "Second View").click();
  await page.keyboard.press("Delete");
  await expect(deleteDialog(page).locator("li")).toHaveCount(0);
  await expect(deleteDialog(page)).toContainText("Are you sure you want to delete the selected element(s)?");
  await deleteDialog(page).getByRole("button", { name: "Yes" }).click();
  await expect(status(page)).toContainText("13 elements, 9 relationships, 1 views");

  // A user folder with a goal, from the context menu.
  await folderRow(page, "Motivation").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "New ▸" }).hover();
  await page.locator('.menu[data-level="1"]').getByRole("menuitem", { name: "Folder" }).click();
  await folderRow(page, "New Folder").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "New ▸" }).hover();
  await page.locator('.menu[data-level="1"]').getByRole("menuitem", { name: "Goal" }).click();
  await expect(status(page)).toContainText("14 elements");
  await folderRow(page, "New Folder").click({ button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Delete/ })
    .click();
  await deleteDialog(page).getByRole("button", { name: "Yes" }).click();
  await expect(status(page)).toContainText("13 elements");
  await expect(folderRow(page, "New Folder")).toHaveCount(0);
  // Archi selects the row before the deleted one afterwards.
  await expect(page.locator("#tree .selected")).toHaveCount(1);

  // Top-level folders can't be deleted: the entry is greyed and the key does nothing.
  await folderRow(page, "Business").click({ button: "right" });
  await expect(page.locator(".menu").getByRole("menuitem", { name: /^Delete/ })).toBeDisabled();
  await page.keyboard.press("Escape");
  await folderRow(page, "Business").click();
  await page.keyboard.press("Delete");
  await expect(deleteDialog(page)).toHaveCount(0);

  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await expect(status(page)).toContainText("13 elements, 9 relationships, 2 views");
});
