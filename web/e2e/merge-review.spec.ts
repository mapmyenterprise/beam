// Merge of two versions with a review (story 177): the versions are picked, what both changed is decided one
// by one, for an object, a kind or everywhere, and the merge goes in as one step, also in a shared model.
// How the core merges: crates/archimate-core/tests/merge3.rs; the decisions: unit/merge-decisions.test.mjs.
import { readFileSync } from "node:fs";
import { ANNA as PEER, MockServer } from "./collab-mock";
import { ADMIN, ANNA, BOB, ensureUsers, newSharedModel, openAs, SERVER, signIn } from "./server";
import { expect, test, type APIRequestContext, type Page } from "./test";

const SCREENS = "test-results/screens";
const BASE = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url), "utf8").replace(/\r/g, "");
const CUSTOMER = 'name="Customer" id="id-50a15649314e4be7a303cc1c540020ab"';
const ROLLOUT = '    <element xsi:type="archimate:WorkPackage" name="Shop Rollout" id="id-5160c21ad8a1407ca65846d0d2985d9c"/>\n';
const ORDER = '<element xsi:type="archimate:BusinessObject" name="Order" id="id-b303bbbee93d49c5ba2003301b5d7325"/>';

function edited(...changes: [from: string, to: string][]) {
  return changes.reduce((xml, [from, to]) => {
    expect(xml.includes(from), from).toBe(true);
    return xml.replace(from, to);
  }, BASE);
}
const crm = (id: string) => `${ORDER}\n    <element xsi:type="archimate:BusinessActor" name="CRM Team" id="${id}"/>`;

const OURS = edited(
  [CUSTOMER, CUSTOMER.replace("Customer", "Client")],
  ["Line one", "Our line"],
  [ORDER, crm("id-crm-ours")],
  ["Shop Rollout", "Rollout 2027"],
);
const THEIRS = edited(
  [CUSTOMER, CUSTOMER.replace("Customer", "Shopper")],
  ["Line one", "Their line"],
  [ORDER, crm("id-crm-theirs")],
  [ROLLOUT, ""],
  ['name="Buyer"', 'name="Purchaser"'],
);
const file = (name: string, xml: string) => ({ name, mimeType: "application/xml", buffer: Buffer.from(xml) });

const review = (page: Page) => page.locator("dialog.merge-review");
const action = (page: Page, name: string) => review(page).locator(`[data-action="${name}"]`);
const question = (page: Page, text: string) => review(page).locator("[data-conflict]", { hasText: text });
const choice = (page: Page, text: string, value: string) => question(page, text).locator(`input[value="${value}"]`);
const tree = (page: Page) => page.locator("#tree");

async function open(page: Page, xml: string, lang = "en") {
  await page.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText(lang === "de" ? "Bereit." : "Ready.");
  await page.setInputFiles("#file", file("anna.archimate", xml));
  await expect(page.locator("#status")).toContainText("Fixture Basic");
}

/** Import ▾ Merge Versions…, with the other version and the state before. */
async function pick(page: Page, theirs: string, base: { xml: string } | { label: string | RegExp }, entry = "Merge Versions…") {
  await page.click("#import-menu");
  await page.locator(".menu").getByRole("menuitem", { name: entry, exact: true }).click();
  const dlg = page.locator("dialog.merge-versions");
  await dlg.locator('[data-field="other"]').setInputFiles(file("bob.archimate", theirs));
  if ("xml" in base) await dlg.locator('[data-field="base-file"]').setInputFiles(file("start.archimate", base.xml));
  else {
    const option = dlg.locator('[data-field="base"] option', { hasText: base.label });
    await dlg.locator('[data-field="base"]').selectOption(await option.getAttribute("value"));
    await expect(dlg.locator('[data-field="base-file"]')).toBeHidden();
  }
  if (entry !== "Merge Versions…" || "label" in base)
    await page.screenshot({ path: `${SCREENS}/177-versions-${entry === "Merge Versions…" ? "en" : "de"}.png` });
  await dlg.locator("button.primary").click();
}

/** Merged with the decisions made so far. */
async function settled(page: Page) {
  await expect(review(page).locator(".imp-tabs")).toBeVisible();
  // A decision waits a moment for the next one.
  await page.waitForTimeout(300);
  await expect(review(page)).not.toHaveAttribute("aria-busy", "true");
}

test("what both changed is decided, the rest comes in, and one undo takes it back", async ({ page }) => {
  await open(page, OURS);
  await pick(page, THEIRS, { xml: BASE });
  await settled(page);
  await expect(review(page).locator("h4")).toHaveText([
    /^Both changed the same \(2\)/,
    /^One deleted what the other changed \(1\)/,
    /^Added by both, it seems \(1\)/,
  ]);
  await expect(review(page).locator(".imp-sum")).toHaveText("Still to decide: 3");
  const name = question(page, "“Client” (Business Actor): Name");
  await expect(name).toContainText("Customer");
  await expect(name).toContainText("bob.archimate:Shopper");
  await expect(name.locator("input:checked")).toHaveCount(0);
  await expect(question(page, "Rollout 2027")).toContainText("deleted");
  await page.screenshot({ path: `${SCREENS}/177-to-decide.png` });

  // By the keyboard, which stays at the question when the versions are merged again.
  await choice(page, "Client” (Business Actor): Name", "theirs").focus();
  await page.keyboard.press("Space");
  await settled(page);
  await expect(review(page).locator(".imp-sum")).toHaveText("Still to decide: 2");
  // The question is called by the name that counts now.
  expect(await page.evaluate(() => [(document.activeElement as HTMLInputElement).value, document.activeElement!.closest("li")?.dataset.conflict])).toEqual([
    "theirs",
    "updateUpdate:id-50a15649314e4be7a303cc1c540020ab:name",
  ]);

  // Both questions about one object, then the deletion, then the two that are one.
  await question(page, ": Name").locator('[data-action="object-ours"]').click();
  await expect(question(page, ": Name").locator('input[value="ours"]')).toBeChecked();
  await expect(question(page, "Documentation").locator('input[value="ours"]')).toBeChecked();
  await choice(page, "Rollout 2027", "theirs").click();
  await choice(page, "CRM Team", "ours").click();
  await settled(page);
  await expect(review(page).locator(".imp-sum")).toHaveText("Everything is decided");
  await action(page, "tab-changes").click();
  await expect(review(page).locator('.cmp-row[data-change="changed"] .cmp-name')).toHaveText(["Purchaser"]);
  await expect(review(page).locator('.cmp-row[data-change="removed"] .cmp-name')).toHaveText(["Rollout 2027"]);
  await page.screenshot({ path: `${SCREENS}/177-changes.png` });
  // Another word on it: everywhere as in the other file.
  await action(page, "tab-conflicts").click();
  await action(page, "all-theirs").click();
  await action(page, "apply").click();
  const done = page.locator("dialog.status-dialog");
  await expect(done).toContainText("“bob.archimate” was merged: 1 removed, 2 changed.");
  await done.getByRole("button", { name: "OK" }).click();
  await expect(tree(page)).toContainText("Shopper");
  await expect(tree(page)).toContainText("Purchaser");
  await expect(tree(page)).not.toContainText("Rollout 2027");
  await expect(tree(page).getByText("CRM Team", { exact: true })).toHaveCount(1);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Merge (Ctrl+Z)");
  await page.click("#undo");
  await expect(tree(page)).toContainText("Client");
  await expect(tree(page)).toContainText("Buyer");
  await expect(page.locator("#undo")).toBeDisabled();
});

test("the state before is the model as it was opened; what is not decided is asked before", async ({ page }) => {
  await open(page, BASE);
  await tree(page).getByText("Customer", { exact: true }).click();
  const field = page.locator('#inspector [data-field="name"]');
  await field.fill("Guest");
  await field.press("Enter");
  await expect(tree(page)).toContainText("Guest");
  await pick(page, THEIRS, { label: "the model as it was opened" });
  await settled(page);
  await expect(review(page).locator(".mrg-versions")).toContainText("Before: the model as it was opened");
  await expect(review(page).locator("h4")).toHaveText([/^Both changed the same \(1\)/]);

  const asked: string[] = [];
  let answer = false;
  page.on("dialog", (d) => {
    asked.push(d.message());
    void (answer ? d.accept() : d.dismiss());
  });
  await action(page, "apply").click();
  await expect.poll(() => asked).toEqual(["Not decided: 1. There Beam takes what it suggests. Merge?"]);
  await expect(action(page, "apply")).toBeEnabled();
  answer = true;
  await action(page, "apply").click();
  await expect(page.locator("dialog.status-dialog")).toContainText("Not decided, so as Beam suggested: 1.");
  await page.locator("dialog.status-dialog").getByRole("button", { name: "OK" }).click();
  await expect(tree(page)).toContainText("Guest");
  await expect(tree(page)).toContainText("Purchaser");
});

test("a file of another model, a damaged one, and names that look like markup", async ({ page }) => {
  await open(page, OURS);
  const error = page.locator("dialog.error-dialog");
  await pick(page, BASE.replace('id="id-fd667ebc0d4c4b1fbbda03667d895592"', 'id="id-other"'), { xml: BASE });
  await expect(error).toContainText("These are not versions of one model");
  await error.getByRole("button", { name: "OK" }).click();
  await pick(page, THEIRS, { xml: "<broken" });
  await expect(error).toContainText("“start.archimate” cannot be read:");
  await error.getByRole("button", { name: "OK" }).click();
  await expect(review(page)).toHaveCount(0);

  await pick(page, THEIRS.replace('name="Shopper"', 'name="&lt;img src=x onerror=alert(1)>"'), { xml: BASE });
  await settled(page);
  await expect(question(page, ": Name")).toContainText("<img src=x onerror=alert(1)>");
  await expect(review(page).locator("img")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(review(page)).toHaveCount(0);
  await expect(page.locator("#undo")).toBeDisabled();
});

test("keys do nothing to the model behind the dialog, also when nothing in it has the focus", async ({ page }) => {
  await open(page, OURS);
  const figures = page.locator("#canvas svg g.node");
  await page.locator('#canvas svg g.node[data-name="Client"]').click();
  const before = await figures.count();
  await pick(page, THEIRS, { xml: BASE });
  await settled(page);
  // As when the focused button is switched off or drawn anew.
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
  for (const key of ["Delete", "Shift+Delete", "Control+x", "F2"]) await page.keyboard.press(key);
  await expect(review(page)).toBeVisible();
  await expect(figures).toHaveCount(before);
  await expect(page.locator("#undo")).toBeDisabled();
  // Without the dialog they work again.
  await page.keyboard.press("Escape");
  await expect(review(page)).toHaveCount(0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press("Delete");
  await expect(page.locator('#canvas svg g.node[data-name="Client"]')).toHaveCount(0);
  await expect(page.locator("#undo")).toBeEnabled();
});

test("others change the model all the time: the merge can be cancelled, gives up by itself, and works when it is quiet", async ({ page }) => {
  // Every merge takes longer than the time between two changes, as with a large model.
  await page.addInitScript(() => {
    const Original = window.Worker;
    window.Worker = class extends Original {
      postMessage(message: unknown, transfer?: unknown) {
        const slow = ["plan", "changes"].includes((message as { type?: string } | null)?.type ?? "");
        setTimeout(() => super.postMessage(message, (transfer ?? []) as Transferable[]), slow ? 400 : 0);
      }
    };
  });
  const server = new MockServer(page);
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(page.locator("#sync-status")).toHaveText(/Synced/);
  let version = server.o.version;
  const change = () => {
    version++;
    const ops = [{ op: "setName" as const, id: "id-b303bbbee93d49c5ba2003301b5d7325", name: `Order ${version}` }];
    server.send({ type: "applied", applied: { version, tx: `tx-${version}`, author: PEER.user, time: Date.now(), label: "Rename", ops } });
  };
  const busy = setInterval(change, 100);
  try {
    // The review shows what there is, although the model never stands still.
    await pick(page, BASE.replace('name="Buyer"', 'name="Purchaser"'), { xml: BASE });
    await settled(page);
    await action(page, "apply").click();
    await expect(review(page)).toHaveAttribute("aria-busy", "true");
    await expect(action(page, "cancel")).toBeEnabled();
    const problem = review(page).locator(".q-error");
    await expect(problem).toContainText("The open model is being changed all the time", { timeout: 15_000 });
    await expect(action(page, "apply")).toBeEnabled();
    await page.screenshot({ path: `${SCREENS}/177-too-busy.png` });
    expect(server.of("submit")).toHaveLength(0);

    // Cancelled in the middle: nothing comes after it.
    await action(page, "apply").click();
    await expect(review(page)).toHaveAttribute("aria-busy", "true");
    await page.keyboard.press("Escape");
    await expect(review(page)).toHaveCount(0);
    await page.waitForTimeout(1000);
    expect(server.of("submit")).toHaveLength(0);
    await expect(page.locator("dialog")).toHaveCount(0);

    await pick(page, BASE.replace('name="Buyer"', 'name="Purchaser"'), { xml: BASE });
    await settled(page);
    clearInterval(busy);
    await action(page, "apply").click();
    await expect(page.locator("dialog.status-dialog")).toContainText("was merged: 1 changed");
    await expect.poll(() => server.of("submit").length).toBe(1);
  } finally {
    clearInterval(busy);
  }
});

test("in German and in a narrow window", async ({ page }) => {
  await open(page, OURS, "de");
  await pick(page, THEIRS, { xml: BASE }, "Fassungen zusammenführen…");
  await settled(page);
  await expect(review(page).locator("h4").first()).toContainText("Beide haben dasselbe geändert");
  await page.screenshot({ path: `${SCREENS}/177-to-decide-de.png` });
  await page.setViewportSize({ width: 480, height: 800 });
  const main = review(page).locator(".imp-main");
  expect(await main.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);
  await page.screenshot({ path: `${SCREENS}/177-narrow-de.png` });
});

test.describe("with the real server", () => {
  test.skip(!SERVER, "beam-server is not built (cargo build -p beam-server)");
  let admin: APIRequestContext;
  test.beforeAll(async ({ playwright }) => {
    admin = await playwright.request.newContext();
    await signIn(admin, ADMIN);
    await ensureUsers(admin);
  });
  test.afterAll(async () => {
    await admin?.dispose();
  });

  test("Bob changes the model while Anna decides: merged again, asked again what is another question now, one undo", async ({ browser }) => {
    const id = await newSharedModel(admin, "Merge review");
    const anna = await openAs(browser, ANNA, id);
    const bob = await openAs(browser, BOB, id);
    const rename = async (from: string, to: string) => {
      await tree(bob.page).getByText(from, { exact: true }).click();
      const name = bob.page.locator('#inspector [data-field="name"]');
      await expect(name).toHaveValue(from);
      await name.fill(to);
      await name.press("Enter");
      await expect(tree(anna.page)).toContainText(to);
    };
    await rename("Customer", "Guest");
    await pick(anna.page, THEIRS, { xml: BASE });
    await settled(anna.page);
    await choice(anna.page, ": Name", "theirs").click();
    await settled(anna.page);
    await rename("Guest", "Visitor");
    await rename("Runtime", "Runtime 2");
    await action(anna.page, "apply").click();
    await expect(review(anna.page).locator(".outdated")).toContainText("The open model was changed meanwhile");
    await expect(review(anna.page).locator(".outdated")).toContainText("Look at these again");
    await expect(question(anna.page, ": Name").locator(".cmp-badge").first()).toHaveText("different now");
    await expect(question(anna.page, ": Name").locator("input:checked")).toHaveCount(0);
    await anna.page.screenshot({ path: `${SCREENS}/177-changed-meanwhile.png` });

    await choice(anna.page, ": Name", "theirs").click();
    await settled(anna.page);
    // Something that asks nothing new holds nothing up.
    await rename("Runtime 2", "Runtime 3");
    await action(anna.page, "apply").click();
    await expect(anna.page.locator("dialog.status-dialog")).toContainText("was merged");
    await anna.page.locator("dialog.status-dialog").getByRole("button", { name: "OK" }).click();
    for (const page of [anna.page, bob.page]) {
      for (const text of ["Shopper", "Purchaser", "Runtime 3"]) await expect(tree(page)).toContainText(text);
      await expect(page.locator("#sync-status")).toHaveText(/Synced/);
    }
    await anna.page.click("#undo");
    for (const text of ["Visitor", "Buyer", "Runtime 3"]) await expect(tree(bob.page)).toContainText(text);
    await anna.context.close();
    await bob.context.close();
  });
});
