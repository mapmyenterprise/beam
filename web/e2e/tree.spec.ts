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
  await expect(page.locator(".inline-edit")).toBeFocused();
  await page.keyboard.press("Enter"); // keeps the default name (story 94)
  await folderRow(page, "New Folder").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "New ▸" }).hover();
  await page.locator('.menu[data-level="1"]').getByRole("menuitem", { name: "Goal" }).click();
  await expect(page.locator(".inline-edit")).toBeFocused();
  await page.keyboard.press("Enter");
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
  // (New Folder was the first row in Motivation: the folder itself.)
  await expect(page.locator("#tree .selected")).toHaveText(["Motivation (1)"]);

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

/** The labels of the rows directly in a folder, in tree order. */
const folderItems = (page: Page, folder: string) => folderRow(page, folder).locator("xpath=..").locator(":scope > .item .name");

test("tree order and labels like Archi: sorted, relationship ends, unused concepts in italics (live)", async ({ page }) => {
  await loadSample(page);
  // Alphabetical, not the model's order (Customer, Buyer, Place Order, Order).
  await expect(folderItems(page, "Business")).toHaveText(["Buyer", "Customer", "Order", "Place Order"]);
  // Relationships: name or default name, then "(source - target)"; sorted by the name only, ties
  // in the model's order.
  await expect(folderItems(page, "Relations")).toHaveText([
    "+ (Sales - Grow Revenue)",
    "Access relation (Place Order - Order)",
    "Assignment relation (Customer - Buyer)",
    "Composition relation (App Server - Runtime)",
    "performs (Buyer - Place Order)",
    "Realization relation (Shop App - Order Service)",
    "Realization relation (Order Record - Order)",
    "Serving relation (Order Service - Place Order)",
    "Triggering relation (Place Order - Junction)",
  ]);
  // Unnamed elements show their default name.
  await expect(folderItems(page, "Other")).toHaveText(["Junction"]);

  // Concepts on no view are italic, and that follows the views live.
  const rollout = treeItem(page, "Shop Rollout");
  await expect(rollout).toHaveClass(/unused/);
  await expect(treeItem(page, "Order Record")).toHaveClass(/unused/);
  await expect(treeItem(page, "Customer")).not.toHaveClass(/unused/);
  await expect(rollout.locator(".name")).toHaveCSS("font-style", "italic");
  await page.screenshot({ path: `${SCREENS}/103-tree-order-labels.png` });

  await rollout.dragTo(page.locator("#canvas svg"), { targetPosition: { x: 950, y: 300 } });
  await expect(node(page, "Shop Rollout")).toHaveCount(1);
  await expect(treeItem(page, "Shop Rollout")).not.toHaveClass(/unused/);
  await node(page, "Shop Rollout").click();
  await page.keyboard.press("Delete");
  await expect(node(page, "Shop Rollout")).toHaveCount(0);
  await expect(treeItem(page, "Shop Rollout")).toHaveClass(/unused/);

  // A rename moves the row to its new place.
  await treeItem(page, "Buyer").click();
  await page.locator('#inspector [data-field="name"]').fill("Zealous Buyer");
  await page.locator('#inspector [data-field="name"]').press("Enter");
  await expect(folderItems(page, "Business")).toHaveText(["Customer", "Order", "Place Order", "Zealous Buyer"]);
});

const selected = (page: Page) => page.locator("#tree .selected");

/** A new user folder in a top-level folder, named in the inspector. */
async function newFolder(page: Page, parent: string, name: string) {
  await folderRow(page, parent).click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "New ▸" }).hover();
  await page.locator('.menu[data-level="1"]').getByRole("menuitem", { name: "Folder" }).click();
  await page.locator('#inspector [data-field="name"]').fill(name);
  await page.locator('#inspector [data-field="name"]').press("Enter");
  await expect(folderRow(page, name)).toHaveCount(1);
}

test("several rows: Ctrl/Shift+click, drag onto a folder, Cut and Paste, each one undo step", async ({ page }) => {
  await loadSample(page);
  await newFolder(page, "Business", "Actors");

  // Ctrl+click adds a row, Ctrl+click again takes it out.
  await treeItem(page, "Buyer").click();
  await treeItem(page, "Order").click({ modifiers: ["Control"] });
  await treeItem(page, "Customer").click({ modifiers: ["Control"] });
  await expect(selected(page)).toHaveText(["Buyer", "Customer", "Order"]);
  await treeItem(page, "Order").click({ modifiers: ["Control"] });
  await expect(selected(page)).toHaveText(["Buyer", "Customer"]);
  await treeItem(page, "Customer").click({ button: "right" });
  await expect(page.locator(".menu .title")).toHaveText("2 selected");
  await page.keyboard.press("Escape");
  await page.screenshot({ path: `${SCREENS}/102-tree-multi-selection.png` });

  // Dragging one of them moves both, in one step.
  await treeItem(page, "Customer").dragTo(folderRow(page, "Actors"));
  await expect(folderRow(page, "Actors")).toHaveText("Actors (2)");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Move Elements (Ctrl+Z)");
  // Archi refuses the whole drop when one row can't go there (another top-level folder).
  await treeItem(page, "Buyer").click();
  await treeItem(page, "Grow Revenue").click({ modifiers: ["Control"] });
  await treeItem(page, "Grow Revenue").dragTo(folderRow(page, "Actors"));
  await expect(folderRow(page, "Actors")).toHaveText("Actors (2)");
  await page.keyboard.press("Control+z");
  await expect(folderRow(page, "Actors")).toHaveText("Actors (0)");

  // Shift+click selects the range; Cut, then Paste on the folder moves them in one step.
  await treeItem(page, "Buyer").click();
  await treeItem(page, "Order").click({ modifiers: ["Shift"] });
  await expect(selected(page)).toHaveText(["Buyer", "Customer", "Order"]);
  await page.keyboard.press("Control+x");
  await expect(treeItem(page, "Customer")).toHaveClass(/cut/);
  await folderRow(page, "Actors").click();
  await page.keyboard.press("Control+v");
  await expect(folderRow(page, "Actors")).toHaveText("Actors (3)");
  await expect(folderItems(page, "Actors")).toHaveText(["Buyer", "Customer", "Order"]);
  await expect(page.locator("#tree .cut")).toHaveCount(0);
  await page.keyboard.press("Control+z");
  await expect(folderRow(page, "Actors")).toHaveText("Actors (0)");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships, 2 views");
});

test("tree keys: arrows (Shift extends), Left/Right on folders, Home, Ctrl+A, Enter opens a view", async ({ page }) => {
  await loadSample(page);
  await treeItem(page, "Buyer").click();
  await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText(["Customer"]);
  // The inspector follows the keyboard.
  await expect(page.locator('#inspector [data-field="name"]')).toHaveValue("Customer");
  await page.keyboard.press("Shift+ArrowDown");
  await expect(selected(page)).toHaveText(["Customer", "Order"]);
  // A plain arrow goes on from the row the keyboard is on (Order), alone.
  await page.keyboard.press("ArrowUp");
  await expect(selected(page)).toHaveText(["Customer"]);
  await page.keyboard.press("ArrowUp");
  await expect(selected(page)).toHaveText(["Buyer"]);

  // Left goes to the folder, then closes it; Right opens it again and goes in.
  await page.keyboard.press("ArrowLeft");
  await expect(selected(page)).toHaveText(["Business (4)"]);
  await page.keyboard.press("ArrowLeft");
  await expect(treeItem(page, "Buyer")).toBeHidden();
  await page.keyboard.press("ArrowRight");
  await expect(treeItem(page, "Buyer")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect(selected(page)).toHaveText(["Buyer"]);

  await page.keyboard.press("Home");
  await expect(selected(page)).toHaveText(["Fixture Basic"]);
  await page.keyboard.press("Control+a");
  const visible = await page.locator("#tree .item:visible, #tree summary:visible").count();
  await expect(selected(page)).toHaveCount(visible);

  // Enter opens a view (Archi's handleOpenAction); the arrows alone don't.
  await treeItem(page, "Main View").click();
  await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText(["Second View"]);
  await expect(page.locator(".tab", { hasText: "Second View" })).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(page.locator(".tab", { hasText: "Second View" })).toHaveClass(/active/);
});
