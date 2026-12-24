// Import with a review (story 61.2): the plan of a CSV set, a model and an Open Exchange file; objects,
// fields and kinds left out; matches, suggestions and conflicts; as Archi does it; a model that changed
// meanwhile; shared models. What the core makes of a selection is tested in Rust
// (crates/archimate-core/tests/import_review.rs), the decisions in unit/import-decisions.test.mjs.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ANNA as PEER_ANNA, MockServer, peer } from "./collab-mock";
import { action, apply, CSV_HEAD, ok, pickImport, planned, review, text } from "./import-helpers";
import { ADMIN, ANNA, BOB, ensureUsers, newSharedModel, openAs, SERVER, signIn } from "./server";

const SCREENS = "test-results/screens";
const FIXTURES = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../tests/fixtures");
const EXCHANGE = path.join(FIXTURES, "exchange");
const MERGE = path.join(EXCHANGE, "merge-source.archimate");
const CUSTOMER = "id-50a15649314e4be7a303cc1c540020ab";
const ORDER = "id-b303bbbee93d49c5ba2003301b5d7325";

const CSV = "CSV into this Model…";
const MODEL = "Model into this Model (merge)…";
const OEF = "Open Exchange File into this Model…";
const csvUpdate = ["elements.csv", "relations.csv", "properties.csv"].map((f) => path.join(EXCHANGE, "csv-update", f));
const elements = (...rows: string[]) => text("elements.csv", CSV_HEAD + rows.join("\n") + "\n");

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships, 2 views");
}

const rows = (page: Page) => review(page).locator(".cmp-row");
const row = (page: Page, name: string | RegExp) => rows(page).filter({ has: page.locator(".cmp-name", { hasText: name }) });
const box = (page: Page, name: string | RegExp) => row(page, name).first().locator(".cmp-box");
const fields = (page: Page) => review(page).locator(".cmp-fields tbody tr");
const kind = (page: Page, name: string) => review(page).locator(`[data-kind="${name}"]`);
const option = (page: Page, name: string) => review(page).locator(`.imp-options [data-field="${name}"]`);
const tab = (page: Page, name: string) => review(page).locator(`#imp-tab-${name}`);
const sum = (page: Page) => review(page).locator(".imp-sum");
const leftOut = (page: Page) => review(page).locator(".imp-left-out");
const status = (page: Page) => page.locator("#status");

async function setOption(page: Page, name: string, on = true) {
  await option(page, name).setChecked(on);
  await planned(page);
}

test("CSV: the plan first, nothing changes until Apply, then one undo step named after the file", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, CSV, csvUpdate);
  await planned(page);
  await expect(review(page).locator("h3")).toHaveText("Import “elements.csv, relations.csv, properties.csv” into “basic.archimate”");
  await expect(sum(page)).toHaveText("6 of 6 changes are taken");
  await row(page, "Customer (updated)").click();
  await expect(fields(page).first()).toHaveText(" NameCustomerCustomer (updated)");
  await page.screenshot({ path: `${SCREENS}/61-csv.png` });
  await expect(page.locator("#tree")).not.toContainText("Billing App");
  await expect(page.locator("#undo")).toBeDisabled();

  // Everything is taken and Apply has the focus: a simple import is one key.
  await action(page, "apply").focus();
  await page.keyboard.press("Enter");
  const done = page.locator("dialog.status-dialog");
  await expect(done).toContainText("was imported: 2 added, 4 changed.");
  await done.locator("summary").click();
  await expect(done.locator(".status-list")).toContainText("Element added: 'Billing App'");
  await page.screenshot({ path: `${SCREENS}/61-done.png` });
  await ok(page);
  await expect(status(page)).toContainText("14 elements, 10 relationships");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Import CSV: elements.csv, relations.csv, properties.csv (Ctrl+Z)");
  await page.keyboard.press("Control+z");
  await expect(status(page)).toContainText("13 elements, 9 relationships");
  await expect(page.locator("#undo")).toBeDisabled();
});

test("a model: an object, a field and a drawing left out; what needs them is named before Apply", async ({ page }) => {
  await loadSample(page);
  const xml = (await fs.readFile(MERGE, "utf8")).replace('name="Shop App"', 'name="Web Shop"');
  await pickImport(page, MODEL, text("theirs.archimate", xml));
  await planned(page);
  await expect(review(page).locator(".imp-hint")).toContainText("They stay as they are unless “Update existing objects and folders” is ticked.");
  await setOption(page, "update");

  // A new object: what needs it is found out and told.
  await box(page, "Payment Gateway").click();
  await expect(box(page, "Payment Gateway")).not.toBeChecked();
  await expect(leftOut(page)).toContainText("needs “Payment Gateway”");
  await expect(leftOut(page).locator("summary")).toHaveText(/^Also stays out because of your decisions \(\d\)$/);
  // Its folder is taken in part.
  await expect(row(page, /^Payments$/)).toHaveAttribute("aria-checked", "mixed");
  await expect(row(page, "Payment Gateway").first()).toHaveAttribute("aria-checked", "false");

  // One field of a changed one.
  await row(page, /^Web Shop$/)
    .first()
    .click();
  const name = fields(page).filter({ hasText: "Name" }).locator("input");
  await name.uncheck();
  // The name that is here stays: only the one of the file is struck out.
  const nameValues = fields(page).filter({ hasText: "Name" }).locator("td");
  await expect(nameValues.last()).toHaveCSS("text-decoration-line", "line-through");
  await expect(nameValues.nth(-2)).toHaveCSS("text-decoration-line", "none");
  await expect(name).toBeFocused();
  await expect(row(page, /^Web Shop$/).first()).toHaveAttribute("aria-checked", "mixed");
  await page.screenshot({ path: `${SCREENS}/61-model.png` });

  const done = await apply(page);
  await expect(done).not.toContainText("Payment Gateway");
  await ok(page);
  await expect(page.locator("#tree")).toContainText("Order API");
  await expect(page.locator("#tree")).not.toContainText("Payment Gateway");
  await page.locator("#tree .item", { hasText: /^Shop App$/ }).click();
  const values = () => page.locator("#inspector input").evaluateAll((all) => all.map((i) => (i as HTMLInputElement).value));
  await expect.poll(values).toContain("Team C");
});

test("whole kinds left out, with an exception; the drawing of a view is one decision", async ({ page }) => {
  await loadSample(page);
  const xml = (await fs.readFile(path.join(FIXTURES, "basic.archimate"), "utf8"))
    .replace('name="Customer"', 'name="Client"')
    .replace('name="Buyer"', 'name="Purchaser"')
    .replace(/<bounds x="(\d+)"/g, '<bounds x="1$1"');
  await pickImport(page, MODEL, text("moved.archimate", xml));
  await planned(page);
  await setOption(page, "update");
  await expect(kind(page, "drawing")).toBeChecked();
  await kind(page, "drawing").uncheck();
  await expect(row(page, /^Main View$/)).toHaveAttribute("aria-checked", "false");
  await kind(page, "element|changed").uncheck();
  await expect(sum(page)).toHaveText(/^0 of \d+ changes are taken$/);
  await expect(action(page, "apply")).toBeDisabled();
  await box(page, "Client").click();
  // A part of the kind: neither on nor off.
  await expect.poll(() => kind(page, "element|changed").evaluate((b) => (b as HTMLInputElement).indeterminate)).toBe(true);
  await page.screenshot({ path: `${SCREENS}/61-kinds.png` });
  const before = await page.locator('#canvas g.node[data-name="Buyer"]').first().getAttribute("data-bounds");
  await apply(page);
  await ok(page);
  await expect(page.locator('#canvas g.node[data-name="Client"]').first()).toBeVisible();
  await expect(page.locator('#canvas g.node[data-name="Buyer"]').first()).toHaveAttribute("data-bounds", before!);
});

test("Open Exchange into this model, by name; a match says why and can be refused", async ({ page }) => {
  await loadSample(page);
  // The same names with other ids: made elsewhere.
  const xml = (await fs.readFile(path.join(EXCHANGE, "merge-source.xml"), "utf8")).replaceAll("id-", "other-");
  await pickImport(page, OEF, text("other.xml", xml));
  await planned(page);
  const added = kind(page, "element|added").locator("xpath=..");
  await expect(added).toContainText("13 Added");
  await setOption(page, "byName");
  await setOption(page, "update");
  await expect(added).toContainText("3 Added");
  await row(page, /^Customer$/)
    .first()
    .click();
  await expect(review(page).locator(".imp-why")).toContainText("In the file: “Customer” · same type and name");
  await expect(
    row(page, /^Customer$/)
      .first()
      .locator(".cmp-badge"),
  ).toHaveText("same type and name");
  await tab(page, "matches").click();
  await expect(review(page).locator("#imp-matches li").first()).toContainText("same type and name");
  await expect(review(page).locator("#imp-matches")).toContainText("Assignment “performs”: Buyer → Place Order · same relationship between the same objects");
  await page.screenshot({ path: `${SCREENS}/61-matches.png` });

  const customer = review(page).locator("#imp-matches li").filter({ hasText: "Customer (Business Actor)" });
  await customer.locator('[data-action="not-same"]').click();
  await expect(customer).toHaveCount(0);
  await expect(added).toContainText("4 Added");
  await expect(review(page).locator("#imp-matches h4")).toHaveText("New, as you said");
  // Asked again it is matched by its name as before.
  await action(page, "ask-again").click();
  await expect(customer).toHaveCount(1);
  await customer.locator('[data-action="not-same"]').click();
  await expect(customer).toHaveCount(0);
  await apply(page);
  await ok(page);
  await expect(status(page)).toContainText("17 elements");
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Import Open Exchange File: other.xml (Ctrl+Z)");
});

test("a property as the key: the object is found whatever it is called", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, CSV, [
    elements('"x9","ApplicationComponent","Web Shop","",""'),
    text("properties.csv", '"ID","Key","Value"\n"x9","owner","Team A"\n'),
  ]);
  await planned(page);
  await expect(kind(page, "element|added")).toBeVisible();
  await expect(option(page, "keyProperty").locator("option")).toContainText(["(no property)", "owner"]);
  await option(page, "keyProperty").selectOption("owner");
  await expect(row(page, "Web Shop").first().locator(".cmp-badge")).toHaveText("same value of “owner”");
  await expect(fields(page).first()).toHaveText(" NameShop AppWeb Shop");
  await expect(kind(page, "element|added")).toHaveCount(0);
});

test("similar names: one confirmed, one refused, and decisions stay when the import is planned again", async ({ page }) => {
  await loadSample(page);
  await pickImport(
    page,
    CSV,
    elements('"x1","BusinessActor","Custommer","New text",""', '"x2","ApplicationComponent","Shop Apps","",""', '"x3","Node","Elsewhere","",""'),
  );
  await planned(page);
  await box(page, "Elsewhere").click();
  await option(page, "similarNames").check();
  const items = review(page).locator("#imp-suggestions li");
  await expect(items).toHaveCount(2);
  await page.screenshot({ path: `${SCREENS}/61-suggestions.png` });
  await items
    .filter({ hasText: "Custommer" })
    .getByRole("button", { name: /^Same as “Customer” \(\d+ % alike\)$/ })
    .click();
  await expect(items).toHaveCount(1);
  // The next question has the focus.
  await expect(items.first().locator("button").first()).toBeFocused();
  await items.getByRole("button", { name: "It Is New" }).click();
  await expect(items).toHaveCount(0);
  await tab(page, "changes").click();
  await expect(row(page, "Custommer")).toHaveAttribute("data-change", "changed");
  await expect(row(page, "Custommer").locator(".cmp-badge")).toHaveText("confirmed by you");
  await expect(row(page, "Shop Apps")).toHaveAttribute("data-change", "added");
  await expect(row(page, "Elsewhere")).toHaveAttribute("aria-checked", "false");
  await apply(page);
  await ok(page);
  await expect(status(page)).toContainText("14 elements");
  await expect(page.locator("#tree")).toContainText("Custommer");
  await expect(page.locator("#tree")).not.toContainText("Elsewhere");
});

test("an option ticked while Beam checks a decision is not lost", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, CSV, elements('"x1","BusinessActor","Customer","New text",""', '"x2","Node","Other","",""'));
  await planned(page);
  // The moment the check on its own begins.
  await review(page).evaluate((dlg) => {
    const seen = new MutationObserver(() => {
      if (dlg.getAttribute("aria-busy") !== "true") return;
      seen.disconnect();
      dlg.querySelector<HTMLInputElement>('[data-field="byName"]')!.click();
    });
    seen.observe(dlg, { attributeFilter: ["aria-busy"] });
  });
  await box(page, "Other").click();
  await expect(row(page, /^Customer$/)).toHaveAttribute("data-change", "changed");
  await expect(option(page, "byName")).toBeChecked();
  await expect(row(page, "Other")).toHaveAttribute("aria-checked", "false");
});

test("a decision about another change is asked for again before Apply", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, CSV, elements('"x1","BusinessActor","Customer","New text",""', '"x2","Node","Other","",""'));
  await planned(page);
  await box(page, "Customer").click();
  // Matched, it is no new element any more, but a change of the one that is here.
  await setOption(page, "byName");
  const asked = review(page).locator(".asked");
  await expect(asked).toContainText("Decide again");
  await expect(asked).toContainText("Customer");
  await expect(row(page, /^Customer$/)).toHaveAttribute("aria-checked", "false");
  await expect(action(page, "apply")).toBeDisabled();
  await page.screenshot({ path: `${SCREENS}/61-decide-again.png` });
  // Back to what it was decided about: nothing to ask.
  await setOption(page, "byName", false);
  await expect(asked).toHaveCount(0);
  await setOption(page, "byName");
  await action(page, "answer").click();
  await expect(asked).toHaveCount(0);
  await expect(row(page, /^Customer$/)).toHaveAttribute("aria-checked", "true");
  await expect(sum(page)).toHaveText("2 of 2 changes are taken");
});

test("conflicts by kind, each with what the import does about it; as Archi does it is one click", async ({ page }) => {
  await loadSample(page);
  const conflicting = [
    elements(`"${ORDER}","Node","Order Server","",""`, '"n1","Node","Host","",""', '"g1","Goal","Aim","",""'),
    text(
      "relations.csv",
      '"ID","Type","Name","Documentation","Source","Target","Specialization"\n' +
        '"r1","CompositionRelationship","","","n1","g1",""\n"r2","AssociationRelationship","lost","","n1","nowhere",""\n',
    ),
  ];
  await pickImport(page, CSV, conflicting);
  await planned(page);
  await expect(tab(page, "conflicts")).toHaveText("⚠ Conflicts 3");
  await tab(page, "conflicts").focus();
  await tab(page, "conflicts").click();
  const of = (name: string) => review(page).locator(`[data-conflict="${name}"]`);
  await expect(of("differentType")).toContainText("“Order Server” (Node) has the id or key of “Order”, which is something else here. It is left out.");
  await expect(of("invalidRelationship")).toContainText("Composition: “Host” → “Aim” is not allowed between these types. It is left out.");
  await expect(of("danglingReference")).toContainText("Association “lost”: “Host” → nowhere needs nowhere: neither here nor coming in. It is left out.");
  await page.screenshot({ path: `${SCREENS}/61-conflicts.png` });
  // The tabs with the arrow keys.
  await page.keyboard.press("ArrowLeft");
  await expect(tab(page, "changes")).toBeFocused();
  await expect(rows(page).first()).toBeVisible();

  // Archi refuses this file: its words, and the review goes on.
  await action(page, "as-archi").click();
  await expect(review(page).getByRole("alert")).toContainText("Archi refuses this file: Found concept with same id but different class");
  await expect(status(page)).toContainText("13 elements");
  await action(page, "cancel").click();
  await expect(review(page)).toHaveCount(0);

  // A model file Archi imports with what ArchiMate does not allow.
  const wrong = `<element xsi:type="archimate:CompositionRelationship" id="r1" source="${CUSTOMER}" target="${ORDER}"/>`;
  const xml = (await fs.readFile(path.join(FIXTURES, "basic.archimate"), "utf8")).replace(
    '<element xsi:type="archimate:AssignmentRelationship"',
    (m) => wrong + m,
  );
  await pickImport(page, MODEL, text("wrong.archimate", xml));
  await expect(review(page).locator(".imp-nothing")).toHaveText("Nothing in the file can be imported as it is; see the conflicts.");
  await action(page, "as-archi").click();
  await expect(page.locator("dialog.status-dialog")).toContainText("was imported as Archi does");
  await ok(page);
  await expect(status(page)).toContainText("13 elements, 10 relationships");
  await expect(page.locator("#tree")).toContainText("Problems (1)");
});

test("nothing to import, a broken file, and Esc", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, MODEL, path.join(FIXTURES, "basic.archimate"));
  await expect(review(page).locator(".imp-nothing")).toHaveText("Nothing to import: all that is in the file is here already.");
  await expect(action(page, "apply")).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(review(page)).toHaveCount(0);
  for (const [entry, name] of [
    [MODEL, "broken.archimate"],
    [OEF, "broken.xml"],
  ]) {
    await pickImport(page, entry, text(name, "<html/>"));
    await expect(page.locator("dialog.error-dialog")).toBeVisible();
    await expect(review(page)).toHaveCount(0);
    await ok(page);
  }
  // With decisions made, closing asks first.
  await pickImport(page, CSV, csvUpdate);
  await planned(page);
  await box(page, "Billing App").click();
  let asked = 0;
  page.on("dialog", (d) => void (asked++ ? d.accept() : d.dismiss()));
  await page.keyboard.press("Escape");
  await expect(review(page)).toBeVisible();
  await action(page, "cancel").click();
  await expect(review(page)).toHaveCount(0);
  expect(asked).toBe(2);
  await expect(page.locator("#undo")).toBeDisabled();
});

test("another model opened closes the review and gives its memory back", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, MODEL, MERGE);
  await planned(page);
  await page.locator("#file").setInputFiles(path.join(FIXTURES, "notation.archimate"));
  await expect(status(page)).toContainText("Fixture Notation");
  await expect(review(page)).toHaveCount(0);
  // And the next one works on the new model.
  await pickImport(page, CSV, elements('"x1","Node","New","",""'));
  await planned(page);
  await expect(review(page).locator("h3")).toContainText("into “notation.archimate”");
  await apply(page);
});

test("hostile texts in names, values, keys, ids and file names stay texts", async ({ page }) => {
  await loadSample(page);
  const evil = `"><img src=x onerror="window.hacked=1"><script>window.hacked=1</script>`;
  const xmlEvil = evil.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
  const csvEvil = evil.replaceAll('"', '""');
  // The open model has such texts as well.
  const own = (await fs.readFile(path.join(FIXTURES, "basic.archimate"), "utf8"))
    .replace('name="Order"', `name="${xmlEvil}"`)
    .replace('key="owner"', `key="${xmlEvil}"`);
  await page.locator("#file").setInputFiles(text(`${evil.slice(2, 20)}.archimate`, own));
  await expect(page.locator("#tree")).toContainText("onerror");

  await pickImport(page, CSV, [
    {
      ...elements(`"x1","BusinessObject","${csvEvil}!","${csvEvil}",""`, `"x2","Node","${csvEvil}","","${csvEvil}"`, `"${ORDER}","Node","${csvEvil}","",""`),
      name: `${evil.replace("</", "")}elements.csv`,
    },
    text(
      "relations.csv",
      `"ID","Type","Name","Documentation","Source","Target","Specialization"\n"r1","CompositionRelationship","${csvEvil}","","x1","${CUSTOMER}",""\n"r2","AssociationRelationship","","","x1","gone",""\n`,
    ),
    text("properties.csv", `"ID","Key","Value"\n"x1","${csvEvil}","${csvEvil}"\n"gone","${csvEvil}","v"\n`),
  ]);
  await planned(page);
  await expect(review(page).locator("h3")).toContainText("onerror");
  await option(page, "similarNames").check();
  await expect(review(page).locator("#imp-suggestions li")).toHaveCount(1);
  await expect(review(page).locator("#imp-suggestions li")).toContainText("onerror");
  await tab(page, "conflicts").click();
  await expect(review(page).locator("#imp-conflicts")).toContainText("onerror");
  await tab(page, "suggestions").click();
  await action(page, "confirm").first().click();
  await expect(tab(page, "suggestions")).toContainText("0");
  await tab(page, "matches").click();
  await expect(review(page).locator("#imp-matches li")).toContainText("onerror");
  await tab(page, "changes").click();
  for (const r of await rows(page).all()) await r.click();
  await page.screenshot({ path: `${SCREENS}/61-hostile.png` });
  await rows(page)
    .filter({ has: page.locator(".cmp-sign.added") })
    .filter({ hasNot: page.locator(".folder") })
    .first()
    .locator(".cmp-box")
    .click();
  await expect(review(page)).not.toHaveAttribute("aria-busy", "true");
  await apply(page);
  await page.locator("dialog.status-dialog summary").click();
  await ok(page);
  await page.locator('#bottom-tabs [data-tab="history"]').click();
  await expect(page.locator("#undo")).toHaveAttribute("title", /onerror/);
  await page.locator("header").click({ button: "right", position: { x: 900, y: 20 } });
  await expect(page.locator(".menu")).toContainText("onerror");
  expect(await page.evaluate(() => "hacked" in window)).toBe(false);
  await expect(page.locator('img[src="x"], image[src="x"], dialog script')).toHaveCount(0);
});

test("keyboard: Space decides in the list, folders and the filter decide for what they show", async ({ page }) => {
  await loadSample(page);
  await pickImport(page, CSV, elements(...["Alpha", "Beta", "Gamma"].flatMap((n) => [`"${n}1","Node","${n} Node","",""`, `"${n}2","Goal","${n} Goal","",""`])));
  await planned(page);
  const tree = review(page).getByRole("tree");
  await tree.focus();
  await page.keyboard.press("Home");
  const first = rows(page).first();
  await expect(first).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("Space");
  await expect(first).toHaveAttribute("aria-checked", "false");
  await expect(rows(page).nth(1)).toHaveAttribute("aria-checked", "false");
  await expect(sum(page)).toHaveText("3 of 6 changes are taken");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Space");
  await expect(first).toHaveAttribute("aria-checked", "mixed");
  await expect(tree).toBeFocused();
  // With the filter on, the folder stands for what is shown.
  await review(page).locator('[data-field="text"]').fill("beta");
  await expect(rows(page)).toHaveCount(4);
  await expect(row(page, /Motivation/)).toHaveAttribute("aria-checked", /true|false/);
  await tree.focus();
  await page.keyboard.press("End");
  await page.keyboard.press("Space");
  await expect(row(page, "Beta Goal")).toHaveAttribute("aria-checked", /true|false/);
  // The page behind gets none of the keys.
  await page.keyboard.press("Delete");
  await expect(status(page)).toContainText("13 elements");
});

test("a large import draws only what is shown, and lists a part at a time", async ({ page }) => {
  await loadSample(page);
  const many = Array.from({ length: 20_000 }, (_, i) => `"n${i}","Node","Node ${i}","",""`);
  // What the page says is painted before the long call.
  await page.evaluate(() => {
    const said: string[] = [];
    Object.assign(window, { said });
    new MutationObserver(() => {
      const text = document.querySelector(".import-review .q-status")?.textContent;
      if (text && !said.includes(text)) requestAnimationFrame(() => said.push(text));
    }).observe(document.body, { childList: true, subtree: true });
  });
  const wrong = Array.from({ length: 500 }, (_, i) => `"r${i}","AssociationRelationship","","","n${i}","gone${i}",""`).join("\n");
  await pickImport(page, CSV, [elements(...many), text("relations.csv", `"ID","Type","Name","Documentation","Source","Target","Specialization"\n${wrong}\n`)]);
  await planned(page);
  await expect(sum(page)).toHaveText("20,000 of 20,000 changes are taken");
  expect(await page.evaluate(() => (window as unknown as { said: string[] }).said)).toContain("Planning…");
  expect(await rows(page).count()).toBeLessThan(600);
  await rows(page).first().locator(".cmp-box").click();
  await expect(sum(page)).toHaveText("0 of 20,000 changes are taken");
  await tab(page, "conflicts").click();
  const listed = review(page).locator("#imp-conflicts li");
  await expect(listed).toHaveCount(100);
  await action(page, "more").first().click();
  await expect(listed).toHaveCount(200);
});

test("German, and the labels in the history and at undo", async ({ page }) => {
  await loadSample(page);
  await page.locator("#language").selectOption("de");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("13 Elemente");
  await pickImport(page, "Modell in dieses Modell (zusammenführen)…", MERGE);
  await planned(page);
  await option(page, "update").check();
  await planned(page);
  await box(page, "Payment Gateway").click();
  await expect(leftOut(page)).toContainText("braucht „Payment Gateway“");
  await page.screenshot({ path: `${SCREENS}/61-german.png` });
  await action(page, "apply").click();
  await expect(page.locator("dialog.status-dialog")).toContainText("„merge-source.archimate“ wurde importiert:");
  await ok(page);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Modell importieren: merge-source.archimate rückgängig (Strg+Z)");
  await page.locator("#tree .item", { hasText: /^Order API$/ }).click();
  await page.locator('#bottom-tabs [data-tab="history"]').click();
  await expect(page.locator("#history strong").first()).toHaveText("Modell importieren: merge-source.archimate");
  await page.screenshot({ path: `${SCREENS}/61-german-history.png` });
  await page.click("#undo");
  await expect(page.locator("#hint")).toContainText("Modell importieren: merge-source.archimate");
  await expect(page.locator("#history strong").first()).toHaveText("Modell importieren: merge-source.archimate rückgängig");
});

test("a window of 400 pixels: everything is reached, nothing to the side", async ({ page }) => {
  await loadSample(page);
  await page.setViewportSize({ width: 400, height: 760 });
  await pickImport(page, MODEL, MERGE);
  await planned(page);
  await setOption(page, "update");
  await box(page, "Payment Gateway").click();
  await expect(leftOut(page)).toBeVisible();
  const main = review(page).locator(".imp-main");
  expect(await main.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
  expect(await review(page).evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
  const button = (await action(page, "apply").boundingBox())!;
  expect(button.y + button.height).toBeLessThanOrEqual(760);
  expect(button.x + button.width).toBeLessThanOrEqual(400);
  await main.evaluate((e) => e.scrollTo(0, 0));
  await page.screenshot({ path: `${SCREENS}/61-narrow.png` });
  await leftOut(page).scrollIntoViewIfNeeded();
  await page.screenshot({ path: `${SCREENS}/61-narrow-below.png` });
  await apply(page);
});

// ── shared models ──

test("too large for the server: said in the review, and a part of it goes through", async ({ page }) => {
  const server = new MockServer(page, { maxMessage: 100_000 });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(status(page)).toContainText("13 elements");
  await pickImport(page, CSV, elements(`"big","BusinessActor","Big","${"x".repeat(200_000)}",""`, '"small","BusinessActor","Small","",""'));
  await planned(page);
  await action(page, "apply").click();
  await expect(review(page).getByRole("alert")).toHaveText(
    "This change is too large for the server (0.2 MB, at most 0.1 MB). Leave out a part of it, and import that part later.",
  );
  await page.screenshot({ path: `${SCREENS}/61-too-large.png` });
  expect(server.of("submit")).toEqual([]);
  await box(page, "Big").click();
  await apply(page);
  await ok(page);
  await expect(status(page)).toContainText("14 elements");
  await expect.poll(() => server.of("submit").length).toBe(1);
  expect(server.of("submit")[0].command).toMatchObject({ type: "applyPatch", label: "Import CSV: elements.csv" });
});

test("the shared model changed between plan and Apply: planned again, with a message; then it goes in", async ({ page }) => {
  const server = new MockServer(page, {
    peers: [{ peer: peer("s-anna", PEER_ANNA.user, "Anna Berg", "#e11d48"), presence: { view: null, selection: [], pointer: null, dragging: null } }],
  });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(status(page)).toContainText("13 elements");
  await pickImport(
    page,
    CSV,
    elements(`"${CUSTOMER}","BusinessActor","Client","",""`, `"${ORDER}","BusinessObject","Purchase","",""`, '"x1","Node","New","",""'),
  );
  await planned(page);
  await box(page, "Purchase").click();
  await expect(sum(page)).toHaveText("2 of 3 changes are taken");
  // The check after a decision would find out as well: here Apply shall.
  await expect(review(page)).toHaveAttribute("data-checked", "true");
  const rename = (version: number, id: string, name: string) =>
    server.send({
      type: "applied",
      applied: { version, tx: `tx-${version}`, author: PEER_ANNA.user, time: Date.now(), label: "Rename", ops: [{ op: "setName", id, name }] },
    });
  rename(4, CUSTOMER, "Customer (Anna)");
  rename(5, ORDER, "Order (Anna)");
  await expect(page.locator("#tree")).toContainText("Order (Anna)");
  await action(page, "apply").click();
  const note = review(page).locator(".outdated");
  await expect(note).toContainText("The model was changed meanwhile, so the import was planned again.");
  await expect(note.locator("button")).toHaveText(["Client"]);
  await expect(row(page, "Client").locator(".cmp-badge")).toHaveText("different now");
  // What was left out is another change now: asked for again, not kept silently.
  await expect(review(page).locator(".asked")).toContainText("Purchase");
  await expect(action(page, "apply")).toBeDisabled();
  await note.locator("button").click();
  await expect(fields(page).first()).toHaveText(" NameCustomer (Anna)Client");
  await page.screenshot({ path: `${SCREENS}/61-outdated.png` });
  await action(page, "refuse").click();
  await apply(page);
  await ok(page);
  await expect(page.locator("#tree")).toContainText("Client");
  await expect(page.locator("#tree")).toContainText("Order (Anna)");
  await expect.poll(() => server.of("submit").length).toBe(1);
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

  test("Anna reviews an import while Bob works: his change is not overwritten unseen, and one undo takes it back", async ({ browser }) => {
    const id = await newSharedModel(admin, "Import review");
    const anna = await openAs(browser, ANNA, id);
    const bob = await openAs(browser, BOB, id);
    await pickImport(anna.page, MODEL, MERGE);
    await planned(anna.page);
    await setOption(anna.page, "update");
    await box(anna.page, "Payment Gateway").click();
    await expect(leftOut(anna.page)).toBeVisible();

    await bob.page.locator('#canvas svg g.node[data-name="Order Service"]').first().click();
    const name = bob.page.locator('#inspector [data-field="name"]');
    await name.fill("Order Service (Bob)");
    await name.press("Enter");
    await expect(anna.page.locator("#tree")).toContainText("Order Service (Bob)");

    await action(anna.page, "apply").click();
    await expect(review(anna.page).locator(".outdated")).toContainText("Order API");
    // Her own decision is still there.
    await expect(row(anna.page, "Payment Gateway").first()).toHaveAttribute("aria-checked", "false");
    await expect(leftOut(anna.page)).toBeVisible();
    await apply(anna.page);
    await ok(anna.page);
    await expect(bob.page.locator("#tree")).toContainText("Order API");
    await expect(bob.page.locator("#tree")).toContainText("Payments View");
    await expect(bob.page.locator("#tree")).not.toContainText("Payment Gateway");
    for (const page of [anna.page, bob.page]) await expect(page.locator("#sync-status")).toHaveText(/Synced/);
    await bob.page.screenshot({ path: `${SCREENS}/61-shared-bob.png` });

    await anna.page.click("#undo");
    await expect(bob.page.locator("#tree")).toContainText("Order Service (Bob)");
    await expect(bob.page.locator("#tree")).not.toContainText("Payments View");
    await anna.context.close();
    await bob.context.close();
  });
});
