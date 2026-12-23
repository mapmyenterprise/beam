// Editor tabs (backlog 43): several views and the visualiser as tabs, close, reorder, split into
// two panes to compare; and Expand / Collapse in the model tree.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const tabs = (page: Page) => page.locator(".editor-pane:not([hidden]) .tab");
const tab = (page: Page, name: string) => page.locator(".tab", { hasText: name });
const labels = (page: Page, pane = 0) => page.locator(`.editor-pane[data-pane="${pane}"] .tab .tab-label`).allTextContents();
const treeItem = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    if (!sessionStorage.getItem("cleared")) {
      localStorage.removeItem("beam.editorSplit");
      localStorage.removeItem("beam.visualiser");
      sessionStorage.setItem("cleared", "1");
    }
  });
});

test("several views as tabs: open, switch, close, reorder", async ({ page }) => {
  await loadSample(page);
  expect(await labels(page)).toEqual(["Main View", "Visualiser"]);
  await expect(tab(page, "Main View")).toHaveClass(/active/);

  // A view from the tree opens as a new tab next to the active one; an open view is just shown.
  await treeItem(page, "Second View").click();
  expect(await labels(page)).toEqual(["Main View", "Second View", "Visualiser"]);
  await expect(tab(page, "Second View")).toHaveClass(/active/);
  await expect(page.locator("#canvas svg g.node")).toHaveCount(await page.locator("#canvas svg g.node").count());
  await treeItem(page, "Main View").click();
  await expect(tabs(page)).toHaveCount(3);
  await expect(tab(page, "Main View")).toHaveClass(/active/);
  await expect(page.locator("#canvas svg g.node[data-name=Buyer]")).toHaveCount(1);

  // Each tab keeps its own zoom.
  await page.click("#zoom-in");
  await expect(page.locator("#zoom-level")).toHaveText("150%");
  await tab(page, "Second View").click();
  await expect(page.locator("#zoom-level")).toHaveText("100%");
  await tab(page, "Main View").click();
  await expect(page.locator("#zoom-level")).toHaveText("150%");

  // Reorder by dragging a tab onto another one.
  await tab(page, "Visualiser").dragTo(tab(page, "Main View"), { targetPosition: { x: 4, y: 8 } });
  expect(await labels(page)).toEqual(["Visualiser", "Main View", "Second View"]);
  await page.screenshot({ path: `${SCREENS}/83-tabs.png` });

  // Close with × (the tab used before takes over), with the middle button, and from the menu.
  await tab(page, "Main View").click();
  await tab(page, "Main View").locator(".tab-close").click();
  expect(await labels(page)).toEqual(["Visualiser", "Second View"]);
  await tab(page, "Second View").click({ button: "middle" });
  expect(await labels(page)).toEqual(["Visualiser"]);
  await expect(page.locator("#visualiser")).toBeVisible();
  await tab(page, "Visualiser").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Close", exact: true }).click();
  await expect(tabs(page)).toHaveCount(0);
  await expect(page.locator(".pane-body .hint")).toContainText("Open a view from the model tree");
  await expect(page.locator("#view-toolbar")).toHaveClass(/inactive/);

  // The ▾ menu brings the visualiser back; renaming a view renames its tab; deleting closes it.
  await page.locator(".tab-menu").first().click();
  await page
    .locator(".menu")
    .getByRole("menuitemcheckbox", { name: /Visualiser/ })
    .click();
  await expect(page.locator("#visualiser")).toBeVisible();
  await treeItem(page, "Second View").click();
  await page.locator("#inspector [data-field=name]").fill("Renamed View");
  await page.locator("#inspector [data-field=name]").press("Enter");
  await expect(tab(page, "Renamed View")).toHaveCount(1);
  await treeItem(page, "Renamed View").click({ button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Delete/ })
    .click();
  await page.locator("dialog.delete-dialog").getByRole("button", { name: "Yes" }).click();
  await expect.poll(() => labels(page)).toEqual(["Visualiser"]);
});

test("split: two views side by side, the other pane is a picture until clicked", async ({ page }) => {
  await loadSample(page);
  await treeItem(page, "Second View").click();
  await tab(page, "Second View").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Split Right" }).click();
  expect(await labels(page, 0)).toEqual(["Main View", "Visualiser"]);
  expect(await labels(page, 1)).toEqual(["Second View"]);
  await expect(page.locator("#editor-area")).toHaveClass(/split/);
  // The live canvas is in the active (right) pane; the left one shows Main View as a picture.
  await expect(page.locator('.editor-pane[data-pane="1"] #canvas')).toHaveCount(1);
  await expect(page.locator('.editor-pane[data-pane="0"] .canvas-mirror svg g.node[data-name=Buyer]')).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/84-split.png` });

  // A click into the picture makes it the live canvas; the right view becomes the picture.
  await page.locator('.editor-pane[data-pane="0"] .canvas-mirror').click({ position: { x: 5, y: 5 } });
  await expect(page.locator('.editor-pane[data-pane="0"] #canvas svg g.node[data-name=Buyer]')).toHaveCount(1);
  await expect(page.locator('.editor-pane[data-pane="1"] .canvas-mirror svg')).toHaveCount(1);
  await expect(tab(page, "Main View")).toHaveClass(/active/);

  // An edit in one pane shows in the other (the same view twice).
  await tab(page, "Main View").click({ button: "right" });
  await page.locator(".menu").getByRole("menuitem", { name: "Open on Other Side Too" }).click();
  expect(await labels(page, 1)).toEqual(["Second View", "Main View"]);
  await page.locator('.editor-pane[data-pane="1"] #canvas svg g.node[data-name=Buyer]').click();
  await page.keyboard.press("F2");
  await expect(page.locator(".inline-edit")).toBeFocused();
  await page.keyboard.type("Client");
  await page.keyboard.press("Enter");
  await expect(page.locator('.editor-pane[data-pane="0"] .canvas-mirror svg g.node[data-name=Client]')).toHaveCount(1);

  // Stacked instead of side by side, then join the panes.
  await page.locator('.editor-pane[data-pane="0"] .tab-menu').click();
  await page
    .locator(".menu")
    .getByRole("menuitemcheckbox", { name: /Stacked/ })
    .click();
  await expect(page.locator("#editor-area")).toHaveCSS("flex-direction", "column");
  await page.locator('.editor-pane[data-pane="0"] .tab-menu').click();
  await page.locator(".menu").getByRole("menuitem", { name: "Join Panes" }).click();
  await expect(page.locator("#editor-area")).not.toHaveClass(/split/);
  await expect(tabs(page)).toHaveCount(4);
});

test("split by dragging: a tab to a pane edge, a view from the tree, the visualiser beside a view", async ({ page }) => {
  await loadSample(page);
  const body = page.locator('.editor-pane[data-pane="0"] .pane-body');
  const box = (await body.boundingBox())!;
  // The visualiser tab dragged to the right edge: the view and the visualiser side by side.
  await tab(page, "Visualiser").dragTo(body, { targetPosition: { x: box.width - 10, y: box.height / 2 } });
  expect(await labels(page, 0)).toEqual(["Main View"]);
  expect(await labels(page, 1)).toEqual(["Visualiser"]);
  // The visualiser follows the selection in the view.
  await tab(page, "Main View").click();
  await page.locator("#canvas svg g.node[data-name=Buyer]").click();
  await expect(page.locator("#visualiser .vis-status")).toHaveText("Buyer · Elements: 3 · Relationships: 2");
  await page.screenshot({ path: `${SCREENS}/85-split-visualiser.png` });

  // Dragging the visualiser back into the left pane joins the panes.
  await tab(page, "Visualiser").dragTo(page.locator('.editor-pane[data-pane="0"] .tab-strip'));
  await expect(page.locator("#editor-area")).not.toHaveClass(/split/);
  expect(await labels(page, 0)).toEqual(["Main View", "Visualiser"]);

  // A view dragged from the model tree onto the bottom edge opens below.
  await treeItem(page, "Second View").dragTo(body, { targetPosition: { x: box.width / 2, y: box.height - 10 } });
  await expect(page.locator("#editor-area")).toHaveCSS("flex-direction", "column");
  expect(await labels(page, 1)).toEqual(["Second View"]);
});

test("model tree: expand and collapse all, a folder branch, Alt+click", async ({ page }) => {
  await loadSample(page);
  const open = () => page.locator("#tree details[data-id][open]").count();
  const all = await page.locator("#tree details[data-id]").count();
  await page.click("#tree-collapse");
  expect(await open()).toBe(0);
  await expect(treeItem(page, "Buyer")).toBeHidden();
  // An edit rebuilds the tree: it stays collapsed.
  await page.click("#tool-select");
  await page.locator("#canvas svg g.node[data-name=Buyer]").click();
  await page.keyboard.press("ArrowRight");
  expect(await open()).toBe(0);
  await page.click("#tree-expand");
  expect(await open()).toBe(all);

  // Folder context menu: Collapse, then Expand (Archi's tree menu).
  const business = page.locator("#tree summary", { hasText: /^Business/ });
  await business.click({ button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Collapse/ })
    .click();
  await expect(treeItem(page, "Buyer")).toBeHidden();
  await business.click({ button: "right" });
  await expect(page.locator(".menu").getByRole("menuitem", { name: /^Collapse/ })).toBeDisabled();
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Expand/ })
    .click();
  await expect(treeItem(page, "Buyer")).toBeVisible();

  // Model root: Collapse all; Ctrl+Numpad* expands everything again.
  await page.locator("#tree .item.model").click({ button: "right" });
  await page
    .locator(".menu")
    .getByRole("menuitem", { name: /^Collapse/ })
    .click();
  expect(await open()).toBe(0);
  await page.locator("#tree .item.model").click();
  await page.keyboard.press("Control+NumpadMultiply");
  expect(await open()).toBe(all);
  await page.keyboard.press("Control+Shift+NumpadDivide");
  expect(await open()).toBe(0);

  // Alt+click on a folder opens it with everything below.
  await page.locator("#tree summary", { hasText: /^Views/ }).click({ modifiers: ["Alt"] });
  await expect(treeItem(page, "Main View")).toBeVisible();
});
