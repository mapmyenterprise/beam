// Change Type (story 97), Archi's "Set Concept Type". The model side is checked against real Archi in
// crates/archimate-core/tests/change_type_oracle.rs; here the menus, the question and the selection.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic");
}

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const row = (page: Page, name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
const menu = (page: Page, level: number) => page.locator(`.menu[data-level="${level}"]`);
const undo = (page: Page) => page.locator("#undo");
const dialog = (page: Page) => page.locator("dialog.change-type-dialog");

async function openTypes(page: Page, ...path: string[]) {
  await menu(page, 0).getByRole("menuitem", { name: "Change Type" }).hover();
  for (const [i, name] of path.entries())
    await menu(page, i + 1)
      .getByRole("menuitem", { name })
      .hover();
}

test("an element on the canvas: the figure stays and shows the new type, one undo step", async ({ page }) => {
  await loadSample(page);
  const id = await node(page, "Order").getAttribute("data-id");
  await node(page, "Order").click({ button: "right" });
  await openTypes(page, "Business");
  await expect(menu(page, 2).getByRole("menuitem", { name: "Business Object" })).toBeDisabled();
  await page.screenshot({ path: `${SCREENS}/97-change-type-menu.png` });
  await menu(page, 2).getByRole("menuitem", { name: "Contract" }).click();
  // Its relationships stay valid: no question.
  await expect(dialog(page)).toHaveCount(0);
  await expect(undo(page)).toHaveAttribute("title", "Undo Set Element Type (Ctrl+Z)");
  await expect(node(page, "Order")).toHaveAttribute("data-id", id!);
  await expect(page.locator("#inspector .insp-head")).toContainText("Contract");
  await expect(page.locator("#tree .selected")).toHaveText(["Order"]);
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
  await page.keyboard.press("Control+z");
  await expect(undo(page)).toBeDisabled();
});

test("several elements in the tree: the question names the relationships that become Associations", async ({ page }) => {
  await loadSample(page);
  await row(page, "Buyer").click();
  await row(page, "Customer").click({ modifiers: ["Control"] });
  await row(page, "Customer").click({ button: "right" });
  await openTypes(page, "Motivation");
  await menu(page, 2).getByRole("menuitem", { name: "Goal" }).click();
  await expect(dialog(page).locator("li")).toHaveText([/Assignment \(Customer - Buyer\)|"performs"/, /Assignment \(Customer - Buyer\)|"performs"/]);
  await page.screenshot({ path: `${SCREENS}/97-change-type-question.png` });
  await dialog(page).getByRole("button", { name: "Cancel" }).click();
  await expect(undo(page)).toBeDisabled();

  await row(page, "Customer").click({ button: "right" });
  await openTypes(page, "Motivation");
  await menu(page, 2).getByRole("menuitem", { name: "Goal" }).click();
  await dialog(page).getByRole("button", { name: "OK" }).click();
  await expect(page.locator("#tree .selected")).toHaveText(["Buyer", "Customer"]);
  await expect(page.locator("#tree")).toContainText("Association relation (Customer - Buyer)");
  await expect(page.locator("#tree summary", { hasText: /^Motivation/ })).toHaveText("Motivation (3)");
  await expect(page.locator("#status")).not.toContainText("invalid");
  await page.screenshot({ path: `${SCREENS}/97-change-type-done.png` });
  await page.keyboard.press("Control+z");
  await expect(page.locator("#tree summary", { hasText: /^Motivation/ })).toHaveText("Motivation (1)");
  await expect(undo(page)).toBeDisabled();
});

test("a relationship: only valid types are offered; a junction has none", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item", { hasText: "Access relation" }).click({ button: "right" });
  await openTypes(page);
  await expect(menu(page, 1).getByRole("menuitem", { disabled: false })).toHaveText(["Association"]);
  await menu(page, 1).getByRole("menuitem", { name: "Association" }).click();
  await expect(page.locator("#tree .selected")).toHaveText(["Association relation (Place Order - Order)"]);
  await expect(undo(page)).toHaveAttribute("title", "Undo Set Relation Type (Ctrl+Z)");

  await row(page, "Junction").click({ button: "right" });
  await expect(menu(page, 0).getByRole("menuitem", { name: "Change Type" })).toBeDisabled();
});
