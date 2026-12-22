// Find/Replace (90c), Duplicate (90d) and the Specializations Manager (14) in the UI. The core
// commands are checked against real Archi in crates/archimate-core/tests (duplicate_oracle.rs,
// find_replace.rs, specializations_manager.rs).
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const SCREENS = "test-results/screens";
const IMAGES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures/images");

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
}

const item = (page: Page, name: string) => page.locator("#tree .item").filter({ has: page.getByText(name, { exact: true }) });
const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const selected = (page: Page) => page.locator("#tree .selected");
const undo = (page: Page) => page.locator("#undo");
const find = (page: Page) => page.locator("dialog.find-replace");
const manager = (page: Page) => page.locator("dialog.specializations");
const button = (page: Page, name: string) => find(page).getByRole("button", { name, exact: true });

test("Find/Replace: Ctrl+H, find in the tree's order without wrapping, options", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item.model").click();
  await page.keyboard.press("Control+h");
  await expect(find(page).locator('[name="find"]')).toBeFocused();
  await page.keyboard.type("order");
  const names = ["Place Order", "Order", "Order Service", "Order Record"];
  await expect(find(page).locator(".find-status")).toHaveText(`${names.length} matches`);

  // The names in the order the tree shows them.
  const shown = (await page.locator("#tree .item:not(.model)").allTextContents()).filter((n) => names.includes(n));
  expect(shown).toHaveLength(names.length);
  for (const name of shown) {
    await page.keyboard.press("Enter");
    await expect(selected(page)).toHaveText([name]);
  }
  await page.keyboard.press("Enter");
  await expect(find(page).locator(".find-status")).toHaveText("Not Found");
  await find(page).getByLabel("Backward").check();
  await button(page, "Find").click();
  await expect(selected(page)).toHaveText([shown[2]]);

  await button(page, "Find All").click();
  await expect(selected(page)).toHaveText(shown);
  await page.screenshot({ path: `${SCREENS}/90c-find-all.png` });

  await find(page).getByLabel("Case Sensitive").check();
  await expect(find(page).locator(".find-status")).toHaveText("0 matches");
  await page.keyboard.press("Escape");
  await expect(find(page)).toHaveCount(0);

  // The options are remembered; Ctrl+F is still the search field.
  await page.keyboard.press("Control+h");
  await expect(find(page).getByLabel("Case Sensitive")).toBeChecked();
  await button(page, "Close").click();
  await page.keyboard.press("Control+f");
  await expect(page.locator("#search")).toBeFocused();
});

test("Find/Replace: Replace changes the selected object, Replace All is one undo step", async ({ page }) => {
  await loadSample(page);
  await page.locator("#tree .item.model").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Find/Replace…" }).click();
  await find(page).locator('[name="find"]').fill("Order");
  await find(page).locator('[name="replace"]').fill("Purchase");
  // The first Replace finds, the next one replaces (Archi).
  await button(page, "Replace").click();
  await expect(undo(page)).toBeDisabled();
  const first = (await selected(page).textContent())!;
  expect(first).toContain("Order");
  await button(page, "Replace").click();
  await expect(selected(page)).toHaveText([first.replace("Order", "Purchase")]);
  await expect(undo(page)).toHaveAttribute("title", "Undo Rename (Ctrl+Z)");

  await button(page, "Replace All").click();
  await expect(find(page).locator(".find-status")).toHaveText("Replaced in 3 objects");
  await expect(node(page, "Purchase Service")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/90c-replace-all.png` });
  await button(page, "Close").click();
  await undo(page).click();
  await expect(node(page, "Order Service")).toHaveCount(1);
  await undo(page).click();
  await expect(undo(page)).toBeDisabled();
  await expect(item(page, first)).toHaveCount(1);
});

test("Duplicate: elements and views of the tree selection, copies selected, copied view open", async ({ page }) => {
  await loadSample(page);
  const figures = await page.locator("#canvas g.node").count();
  await item(page, "Customer").click();
  await item(page, "Main View").click({ modifiers: ["Control"] });
  await page.locator("#tree").press("Control+d");
  await expect(page.locator("#status")).toContainText("14 elements, 9 relationships, 3 views");
  await expect(undo(page)).toHaveAttribute("title", "Undo Duplicate (Ctrl+Z)");
  await expect(selected(page)).toHaveText(["Customer (copy)", "Main View (copy)"]);
  await expect(page.getByRole("tab", { name: "Main View (copy)" })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator("#canvas g.node")).toHaveCount(figures);
  await page.screenshot({ path: `${SCREENS}/90d-duplicate.png` });
  await undo(page).click();
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships, 2 views");
  await expect(undo(page)).toBeDisabled();

  // In the menu for elements and views, not for folders.
  await item(page, "Customer").click({ button: "right" });
  await page.getByRole("menuitem", { name: /^Duplicate/ }).click();
  await expect(selected(page)).toHaveText(["Customer (copy)"]);
  await page.locator("#tree summary", { hasText: /^Business/ }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: /^Rename/ })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /^Duplicate/ })).toHaveCount(0);
});

test("Specializations Manager: create with an image, assign in the inspector, rules, delete", async ({ page }) => {
  await loadSample(page);
  await node(page, "Customer").click();
  const field = page.locator('#inspector [data-field="specialization"]');
  await expect(field.locator("option")).toHaveText(["(none)"]);
  await page.getByTitle("Open Specializations Manager…").click();
  const rows = manager(page).locator("tbody tr");
  const act = (name: string) => manager(page).getByRole("button", { name, exact: true });

  // New: the selected concept's type, "Specialization 1", the name in editing.
  await act("New").click();
  await expect(rows.locator('[data-field="name"]')).toHaveValue("Specialization 1");
  await expect(rows.locator('[data-field="name"]')).toBeFocused();
  await expect(rows.locator('[data-field="type"]')).toHaveValue("BusinessActor");
  await page.keyboard.type("VIP");
  await act("Choose Image…").click();
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Open from File…" }).click();
  await (await chooser).setFiles(path.join(IMAGES, "red-circle-32x32.png"));
  await expect(manager(page).locator(".spec-preview img")).toBeVisible();

  // The same name for the same type (ignoring case) is not taken; for another type it is.
  await act("New").click();
  await rows.nth(1).locator('[data-field="name"]').fill("vip");
  await page.keyboard.press("Enter");
  await expect(rows.nth(1).locator('[data-field="name"]')).toHaveValue("Specialization 1");
  await rows.nth(1).locator('[data-field="type"]').selectOption("ServingRelationship");
  await expect(act("Choose Image…")).toBeDisabled();
  await rows.nth(1).locator('[data-field="name"]').fill("vip");
  await page.screenshot({ path: `${SCREENS}/14-manager.png` });
  await act("OK").click();
  await expect(manager(page)).toHaveCount(0);
  await expect(undo(page)).toHaveAttribute("title", "Undo Change Specializations (Ctrl+Z)");

  // Assign: only specializations of the concept's type are offered.
  await expect(field.locator("option")).toHaveText(["(none)", "VIP"]);
  await field.selectOption({ label: "VIP" });
  await expect(undo(page)).toHaveAttribute("title", "Undo Set Specialization (Ctrl+Z)");
  await expect(node(page, "Customer").locator("image")).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/14-assigned.png` });

  // In use: the type is fixed, one instance; Delete asks and takes it off Customer.
  await page.locator("header").click({ button: "right", position: { x: 640, y: 10 } });
  await page.getByRole("menuitem", { name: "Specializations Manager…" }).click();
  const vip = manager(page).locator('tr[data-name="VIP"]');
  await expect(vip.locator('[data-field="type"]')).toBeDisabled();
  await expect(vip.locator(".spec-usage")).toHaveText("1");
  await rows.nth(0).locator(".spec-usage").click();
  await rows
    .nth(1)
    .locator(".spec-usage")
    .click({ modifiers: ["Control"] });
  await expect(manager(page).locator("tr.selected")).toHaveCount(2);
  page.once("dialog", (d) => void d.accept());
  await act("Delete").click();
  await expect(rows).toHaveCount(0);
  await act("OK").click();
  await expect(field.locator("option")).toHaveText(["(none)"]);
  await expect(node(page, "Customer").locator("image")).toHaveCount(0);

  // One step back: the specialization, its image and the assignment.
  await undo(page).click();
  await expect(field).not.toHaveValue("");
  await expect(node(page, "Customer").locator("image")).toHaveCount(1);
});
