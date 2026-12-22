// Names edited in place (story 94), as in Archi: over the figure, at a connection's label, in the tree.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic");
}

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const editor = (page: Page) => page.locator("textarea.inline-edit");
const undo = (page: Page) => page.locator("#undo");
const row = (page: Page, name: string) => page.locator("#tree .item .name", { hasText: new RegExp(`^${name}$`) });

/** Page position of a point in view coordinates. */
async function at(page: Page, x: number, y: number) {
  const r = await page.locator("#canvas svg").boundingBox();
  return { x: r!.x + x, y: r!.y + y };
}

/** Middle of a figure's text, in page coordinates. */
async function textOf(page: Page, name: string) {
  const [x, y, w, h] = (await node(page, name).getAttribute("data-text"))!.split(" ").map(Number);
  return at(page, x + w / 2, y + h / 2);
}

test("a click on a selected label, a double-click on it and F2 edit the name on the figure", async ({ page }) => {
  await loadSample(page);
  const text = await textOf(page, "Customer");
  await page.mouse.click(text.x, text.y);
  await page.waitForTimeout(600);
  await expect(editor(page)).toHaveCount(0); // the first click only selects
  await page.mouse.click(text.x, text.y);
  await expect(editor(page)).toHaveValue("Customer");
  await page.screenshot({ path: `${SCREENS}/94-edit-name.png` });
  // The whole name is selected: typing replaces it. Enter commits, one Rename step.
  await page.keyboard.type("Client");
  await page.keyboard.press("Enter");
  await expect(editor(page)).toHaveCount(0);
  await expect(node(page, "Client")).toHaveCount(1);
  await expect(row(page, "Client")).toHaveCount(1);
  await expect(undo(page)).toHaveAttribute("title", "Undo Rename (Ctrl+Z)");
  await page.keyboard.press("Control+z");
  await expect(node(page, "Customer")).toHaveCount(1);
  await expect(undo(page)).toBeDisabled();

  // Double-click on the text; Esc cancels.
  await page.mouse.dblclick(text.x, text.y);
  await expect(editor(page)).toBeFocused();
  await page.keyboard.type("Nobody");
  await page.keyboard.press("Escape");
  await expect(editor(page)).toHaveCount(0);
  await expect(node(page, "Customer")).toHaveCount(1);
  await expect(undo(page)).toBeDisabled();

  // F2; Backspace while editing is the text's; a click outside commits.
  await page.keyboard.press("F2");
  await expect(editor(page)).toBeFocused();
  await page.keyboard.press("End");
  await page.keyboard.press("Backspace");
  const empty = await at(page, 780, 560);
  await page.mouse.click(empty.x, empty.y);
  await expect(node(page, "Custome")).toHaveCount(1);
  await expect(editor(page)).toHaveCount(0);
});

test("a double-click off the text goes to the properties; a drag does not edit", async ({ page }) => {
  await loadSample(page);
  const text = await textOf(page, "Customer");
  await page.mouse.dblclick(text.x, text.y + 28);
  await expect(page.locator('#inspector [data-field="name"]')).toBeFocused();
  await expect(editor(page)).toHaveCount(0);

  await page.mouse.move(text.x, text.y);
  await page.mouse.down();
  await page.mouse.move(text.x + 40, text.y + 40, { steps: 4 });
  await page.mouse.up();
  await expect(undo(page)).toBeEnabled();
  await page.waitForTimeout(600);
  await expect(editor(page)).toHaveCount(0);
});

test("notes edit on several lines, groups and connections at their label", async ({ page }) => {
  await loadSample(page);
  await page.locator("#canvas svg g.node", { hasText: "A note with" }).click();
  await page.keyboard.press("F2");
  await expect(editor(page)).toHaveValue("A note with\ntwo lines");
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("and a third");
  await page.screenshot({ path: `${SCREENS}/94-edit-note.png` });
  await page.keyboard.press("Control+Enter");
  await expect(editor(page)).toHaveCount(0);
  await expect(page.locator("#canvas svg")).toContainText("and a third");
  await page.keyboard.press("Control+z");
  await expect(page.locator("#canvas svg")).not.toContainText("and a third");

  const group = await textOf(page, "Strategy");
  await page.mouse.dblclick(group.x, group.y);
  await expect(editor(page)).toHaveValue("Strategy");
  await page.keyboard.type("Plans");
  await page.keyboard.press("Tab");
  await expect(node(page, "Plans")).toHaveCount(1);

  await page.locator("#canvas svg .conn-label").first().dblclick();
  await expect(editor(page)).toHaveValue("performs");
  await page.keyboard.type("does");
  await page.screenshot({ path: `${SCREENS}/94-edit-connection.png` });
  await page.keyboard.press("Enter");
  await expect(page.locator("#tree")).toContainText("does (Buyer - Place Order)");
});

test("new figures open in editing with the default name selected; the setting switches it off", async ({ page }) => {
  await loadSample(page);
  const place = async (kind: string, x: number, y: number) => {
    await page.locator(`.palette-item[data-kind="${kind}"]`).click();
    const p = await at(page, x, y);
    await page.mouse.click(p.x, p.y);
  };
  await place("BusinessActor", 420, 260);
  await expect(editor(page)).toHaveValue("Business Actor");
  await page.keyboard.type("Clerk");
  // The next press commits first.
  await place("Note", 380, 560);
  await expect(node(page, "Clerk")).toHaveCount(1);
  await expect(editor(page)).toHaveValue("");
  await page.keyboard.type("Remember");
  await page.keyboard.press("Control+Enter");
  await expect(page.locator("#canvas svg")).toContainText("Remember");
  // A junction shows no name, so there is nothing to edit.
  await place("Junction", 600, 260);
  await page.waitForTimeout(100);
  await expect(editor(page)).toHaveCount(0);

  await page.evaluate(() => localStorage.setItem("beam.canvas", JSON.stringify({ editNewName: false })));
  await page.reload();
  await expect(page.locator("#canvas svg g.node").first()).toBeVisible();
  await place("Group", 80, 100);
  await expect(node(page, "Group")).toHaveCount(1);
  await page.waitForTimeout(100);
  await expect(editor(page)).toHaveCount(0);
});

test("the tree renames in place: F2, the menu, new folders; a click on another row commits", async ({ page }) => {
  await loadSample(page);
  await row(page, "Customer").click();
  await page.keyboard.press("F2");
  await expect(editor(page)).toHaveValue("Customer");
  await page.keyboard.type("Client");
  await page.screenshot({ path: `${SCREENS}/94-edit-tree.png` });
  await page.keyboard.press("Enter");
  await expect(row(page, "Client")).toHaveCount(1);
  await expect(node(page, "Client")).toHaveCount(1);
  // The keyboard is back in the tree.
  await page.keyboard.press("F2");
  await expect(editor(page)).toBeFocused();
  await page.keyboard.type("Purchaser");
  await row(page, "Order").click();
  await expect(row(page, "Purchaser")).toHaveCount(1);
  await expect(page.locator("#tree .selected")).toHaveText(["Order"]);

  const menu = page.locator(".menu");
  await page.locator("#tree summary", { hasText: /^Business/ }).click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: /^Rename/ })).toBeDisabled();
  await menu.getByRole("menuitem", { name: "New ▸" }).click();
  await menu.getByRole("menuitem", { name: "Folder", exact: true }).click();
  await expect(editor(page)).toHaveValue("New Folder");
  await page.keyboard.type("People");
  await page.keyboard.press("Enter");
  await expect(page.locator("#tree summary", { hasText: /^People \(0\)$/ })).toHaveCount(1);

  // An unnamed relationship shows its default name but is edited from its real, empty one.
  await page.locator("#tree .item", { hasText: "Serving relation" }).click({ button: "right" });
  await menu.getByRole("menuitem", { name: /^Rename/ }).click();
  await expect(editor(page)).toHaveValue("");
  await page.keyboard.type("supports");
  await page.keyboard.press("Enter");
  await expect(page.locator("#tree")).toContainText("supports (Order Service - Place Order)");
});
