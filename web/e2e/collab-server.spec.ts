// Two people on one shared model, against the real `beam-server` (backlog 19.3 web client sync,
// 19.5 presence, 19.6 per-user undo): Anna and Bob each in their own browser context. A change in one
// window appears in the other, concurrent moves end the same in both, a change of Bob's that Anna's
// delete makes impossible is discarded with a notice, Bob sees Anna's selection, and Anna's undo never
// touches Bob's change. The rebase itself is tested in Rust (crates/archimate-core/tests/sync_*.rs),
// the server in crates/beam-server/tests; this checks that the browser drives them.
import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN, ANNA, BOB, SERVER, ensureUsers, newSharedModel, openAs, signIn } from "./server";

const SCREENS = "test-results/screens";
const CUSTOMER_FIGURE = "id-84ad6d43d1074faebf554f76ee53059c";

test.skip(!SERVER, "beam-server is not built (cargo build -p beam-server)");
// Two browsers and a server per test: one test at a time keeps them apart.
test.describe.configure({ mode: "serial" });

let admin: APIRequestContext;

test.beforeAll(async ({ playwright }) => {
  admin = await playwright.request.newContext();
  await signIn(admin, ADMIN);
  await ensureUsers(admin);
});

test.afterAll(async () => {
  await admin?.dispose();
});

const node = (page: Page, name: string) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
const bounds = async (page: Page, name: string) => (await node(page, name).getAttribute("data-bounds"))!.split(" ").map(Number);

/** Drag a figure by (dx, dy) screen pixels at zoom 100 %. */
async function drag(page: Page, name: string, dx: number, dy: number) {
  // The canvas may be scrolled (a figure placed far right scrolls it): bring the figure into view.
  await node(page, name).scrollIntoViewIfNeeded();
  const b = (await node(page, name).boundingBox())!;
  await page.mouse.move(b.x + 20, b.y + 10);
  await page.mouse.down();
  await page.mouse.move(b.x + 20 + dx, b.y + 10 + dy, { steps: 6 });
  await page.mouse.up();
}

async function rename(page: Page, figure: string, name: string) {
  await node(page, figure).click();
  const input = page.locator('#inspector [data-field="name"]');
  await input.fill(name);
  await input.press("Enter");
}

test("a change in one window appears in the other; concurrent moves end the same in both", async ({ browser }) => {
  const id = await newSharedModel(admin, "Create and move");
  const anna = await openAs(browser, ANNA, id);
  const bob = await openAs(browser, BOB, id);
  // Each sees the other.
  await expect(anna.page.locator("#avatars .avatar")).toHaveCount(2);
  await expect(bob.page.locator("#avatars .avatar")).toHaveCount(2);

  // Anna creates a Business Service and names it; Bob gets it.
  await anna.page.click(`#palette .palette-item[data-kind="BusinessService"]`);
  const svg = (await anna.page.locator("#canvas svg").boundingBox())!;
  await anna.page.mouse.click(svg.x + 900, svg.y + 120);
  await expect(node(anna.page, "Business Service")).toHaveCount(1);
  await rename(anna.page, "Business Service", "Anna's Service");
  await expect(node(bob.page, "Anna's Service")).toHaveCount(1);
  await expect(bob.page.locator("#status")).toContainText("14 elements");
  await expect(bob.page.locator("#tree")).toContainText("Anna's Service");

  // Both move at the same time: Anna moves Customer, Bob moves Order.
  const customer = await bounds(anna.page, "Customer");
  const order = await bounds(bob.page, "Order");
  await Promise.all([drag(anna.page, "Customer", 100, 40), drag(bob.page, "Order", 0, 80)]);
  for (const page of [anna.page, bob.page]) {
    await expect.poll(() => bounds(page, "Customer")).toEqual([customer[0] + 100, customer[1] + 40, customer[2], customer[3]]);
    await expect.poll(() => bounds(page, "Order")).toEqual([order[0], order[1] + 80, order[2], order[3]]);
    await expect(page.locator("#sync-status")).toHaveText(/Synced/);
  }
  await anna.page.screenshot({ path: `${SCREENS}/collab-server-01-anna.png` });
  await bob.page.screenshot({ path: `${SCREENS}/collab-server-01-bob.png` });

  // The same figure moved by both: the last move wins, in both windows.
  await Promise.all([drag(anna.page, "Anna's Service", 0, 60), drag(bob.page, "Anna's Service", -200, 0)]);
  await expect.poll(async () => JSON.stringify(await bounds(anna.page, "Anna's Service"))).toBe(JSON.stringify(await bounds(bob.page, "Anna's Service")));
  await expect.poll(async () => JSON.stringify(await bounds(bob.page, "Anna's Service"))).toBe(JSON.stringify(await bounds(anna.page, "Anna's Service")));
  await anna.context.close();
  await bob.context.close();
});

test("delete against edit: Bob's rename of what Anna deleted is discarded, with a notice", async ({ browser }) => {
  const id = await newSharedModel(admin, "Delete against edit");
  const anna = await openAs(browser, ANNA, id);
  // Bob's messages to the server are held back while Anna deletes, so his rename is still his own
  // (pending) when her delete arrives: the rebase cannot run it again.
  let hold = false;
  const held: string[] = [];
  const bobContext = await browser.newContext({ viewport: { width: 1400, height: 1100 } });
  await signIn(bobContext.request, BOB);
  const bobPage = await bobContext.newPage();
  let toServer: { send(m: string): void } | null = null;
  await bobPage.routeWebSocket(/\/api\/models\/[^/]+\/ws$/, (ws) => {
    const server = ws.connectToServer();
    toServer = server;
    ws.onMessage((m) => (hold ? held.push(String(m)) : server.send(m)));
    server.onMessage((m) => ws.send(m));
  });
  await bobPage.goto(`${SERVER}/m/${id}`);
  await expect(bobPage.locator("#sync-status")).toHaveText(/Synced/, { timeout: 15_000 });

  hold = true;
  await rename(bobPage, "Order", "Order (Bob)");
  await expect(bobPage.locator("#sync-status")).toHaveText(/Syncing/);
  await expect(node(bobPage, "Order (Bob)")).toHaveCount(1);

  anna.page.once("dialog", (d) => void d.accept());
  await node(anna.page, "Order").click();
  await anna.page.keyboard.press("Shift+Delete");
  await expect(node(anna.page, "Order")).toHaveCount(0);

  // Anna's delete reaches Bob: his rename cannot be kept.
  const notice = bobPage.locator("#notices .notice");
  await expect(notice).toHaveText(/Your rename of 'Order' was discarded: deleted by Anna Berg/);
  await expect(node(bobPage, "Order (Bob)")).toHaveCount(0);
  await expect(bobPage.locator("#tree")).not.toContainText("Order (Bob)");
  await bobPage.screenshot({ path: `${SCREENS}/collab-server-02-bob-notice.png` });
  await anna.page.screenshot({ path: `${SCREENS}/collab-server-02-anna.png` });

  // His held message reaches the server late: refused there, no second notice, both agree.
  hold = false;
  for (const m of held.splice(0)) toServer!.send(m);
  await expect(bobPage.locator("#sync-status")).toHaveText(/Synced/);
  await expect(notice).toHaveCount(1);
  await expect(bobPage.locator("#status")).toContainText("12 elements");
  await expect(anna.page.locator("#status")).toContainText("12 elements");
  await anna.context.close();
  await bobContext.close();
});

test("presence: Bob sees what Anna selected, her view and her pointer", async ({ browser }) => {
  const id = await newSharedModel(admin, "Presence");
  const anna = await openAs(browser, ANNA, id);
  const bob = await openAs(browser, BOB, id);
  await node(anna.page, "Customer").click();
  const outline = bob.page.locator(`#canvas .presence-outline[data-id="${CUSTOMER_FIGURE}"]`);
  await expect(outline).toHaveCount(1);
  await expect(bob.page.locator("#canvas .presence-tag").first()).toHaveText(ANNA.name);
  // Her colour is the one of her avatar.
  const color = await bob.page.locator("#avatars .avatar:not(.you)").evaluate((a) => (a as HTMLElement).style.getPropertyValue("--peer"));
  await expect(outline).toHaveAttribute("stroke", color);
  // Her pointer over the canvas, and the dot next to her view in the tree.
  const svg = (await anna.page.locator("#canvas svg").boundingBox())!;
  await anna.page.mouse.move(svg.x + 600, svg.y + 300);
  await expect(bob.page.locator("#canvas .presence-pointer")).toHaveCount(1);
  await expect(bob.page.locator("#tree .item.view.active .presence-dot")).toHaveCount(1);
  await bob.page.screenshot({ path: `${SCREENS}/collab-server-03-bob-sees-anna.png` });
  // She selects the concept in the model tree: its figure is outlined too.
  await anna.page.locator("#tree .item", { hasText: /^Order$/ }).click();
  await expect(bob.page.locator("#canvas .presence-outline")).toHaveCount(1);
  await anna.context.close();
  await bob.context.close();
});

test("per-user undo: Anna's Ctrl+Z takes back her own change, never Bob's later one", async ({ browser }) => {
  const id = await newSharedModel(admin, "Undo");
  const anna = await openAs(browser, ANNA, id);
  const bob = await openAs(browser, BOB, id);
  await rename(anna.page, "Customer", "Customer (Anna)");
  await expect(node(bob.page, "Customer (Anna)")).toHaveCount(1);
  await rename(bob.page, "Buyer", "Buyer (Bob)");
  await expect(node(anna.page, "Buyer (Bob)")).toHaveCount(1);

  // Bob's change is the newest in the model; Anna's undo still takes back her own.
  await anna.page.locator("#canvas").click({ position: { x: 700, y: 600 } });
  await anna.page.keyboard.press("Control+z");
  for (const page of [anna.page, bob.page]) {
    await expect(node(page, "Customer")).toHaveCount(1);
    await expect(node(page, "Buyer (Bob)")).toHaveCount(1);
  }
  // Nothing more of hers to undo: Bob's rename stays.
  await anna.page.keyboard.press("Control+z");
  await expect(node(bob.page, "Buyer (Bob)")).toHaveCount(1);
  await expect(node(anna.page, "Buyer (Bob)")).toHaveCount(1);
  // Redo brings hers back.
  await anna.page.keyboard.press("Control+y");
  await expect(node(bob.page, "Customer (Anna)")).toHaveCount(1);
  await anna.page.screenshot({ path: `${SCREENS}/collab-server-04-undo-anna.png` });
  await bob.page.screenshot({ path: `${SCREENS}/collab-server-04-undo-bob.png` });
  await anna.context.close();
  await bob.context.close();
});

test("the History tab names the authors, also one who has left", async ({ browser }) => {
  const id = await newSharedModel(admin, "History");
  const anna = await openAs(browser, ANNA, id);
  const bob = await openAs(browser, BOB, id);
  await rename(anna.page, "Customer", "Customer (Anna)");
  await expect(node(bob.page, "Customer (Anna)")).toHaveCount(1);
  await anna.context.close();
  await expect(bob.page.locator("#avatars .avatar")).toHaveCount(1);

  await node(bob.page, "Customer (Anna)").click();
  await bob.page.getByRole("tab", { name: "History" }).click();
  await expect(bob.page.locator("#history")).toContainText("Anna Berg");
  // Bob's own change shows as his, with the version the server gave it.
  await bob.page.getByRole("tab", { name: "Properties" }).click();
  await rename(bob.page, "Customer (Anna)", "Customer (Bob)");
  await bob.page.getByRole("tab", { name: "History" }).click();
  await expect(bob.page.locator("#history")).toContainText("Bob Stone");
  await expect(bob.page.locator("#history")).not.toContainText("u-");
  await bob.page.screenshot({ path: `${SCREENS}/collab-server-05-history.png` });
  await bob.context.close();
});

test("a session that ends elsewhere asks to sign in again and goes on with the model", async ({ browser }) => {
  const id = await newSharedModel(admin, "Signed out");
  const anna = await openAs(browser, ANNA, id);
  await anna.context.request.post(`${SERVER}/api/logout`);
  const page = anna.page.locator("dialog[open]");
  await expect(page).toContainText("Your session on the server has ended");
  await anna.page.screenshot({ path: `${SCREENS}/collab-server-06-signed-out.png` });
  await page.getByLabel("User name").fill(ANNA.username);
  await page.getByLabel("Password").fill(ANNA.password);
  await page.getByRole("button", { name: "Sign In" }).click();
  await expect(page).toHaveCount(0);
  await expect(anna.page.locator("#sync-status")).toHaveText(/Synced/);
  await expect(node(anna.page, "Customer")).toHaveCount(1);
  await anna.context.close();
});

test("a lost connection is made again; what was changed meanwhile, here and there, ends up in both windows", async ({ browser }) => {
  const id = await newSharedModel(admin, "Reconnect");
  const anna = await openAs(browser, ANNA, id);
  const bobContext = await browser.newContext({ viewport: { width: 1400, height: 1100 } });
  await signIn(bobContext.request, BOB);
  const bobPage = await bobContext.newPage();
  let online = true;
  let cut: () => void = () => undefined;
  await bobPage.routeWebSocket(/\/api\/models\/[^/]+\/ws$/, (ws) => {
    if (!online) return void ws.close();
    const server = ws.connectToServer();
    cut = () => {
      void server.close();
      void ws.close();
    };
  });
  await bobPage.goto(`${SERVER}/m/${id}`);
  await expect(bobPage.locator("#sync-status")).toHaveText(/Synced/, { timeout: 15_000 });

  online = false;
  cut();
  await expect(bobPage.locator("#sync-status")).toHaveText(/Offline/);
  await rename(bobPage, "Order", "Order (Bob)");
  await expect(bobPage.locator("#sync-status")).toHaveText(/1 change waiting/);
  await rename(anna.page, "Buyer", "Buyer (Anna)");
  await bobPage.screenshot({ path: `${SCREENS}/collab-server-07-offline.png` });

  online = true;
  await expect(bobPage.locator("#sync-status")).toHaveText(/Synced/, { timeout: 20_000 });
  for (const page of [anna.page, bobPage]) {
    await expect(node(page, "Order (Bob)")).toHaveCount(1);
    await expect(node(page, "Buyer (Anna)")).toHaveCount(1);
  }
  // And it goes on: the next change of each reaches the other.
  await rename(anna.page, "Customer", "Customer (Anna)");
  await expect(node(bobPage, "Customer (Anna)")).toHaveCount(1);
  await rename(bobPage, "Shop App", "Shop App (Bob)");
  await expect(node(anna.page, "Shop App (Bob)")).toHaveCount(1);
  await anna.context.close();
  await bobContext.close();
});

test("an import and a script run are shared, and each user takes back only their own (story 144)", async ({ browser }) => {
  const id = await newSharedModel(admin, "Import and script");
  const anna = await openAs(browser, ANNA, id);
  const bob = await openAs(browser, BOB, id);

  // Anna imports a CSV file: Bob sees what it brought.
  await anna.page.click("#import-menu");
  const [chooser] = await Promise.all([
    anna.page.waitForEvent("filechooser"),
    anna.page.locator(".menu").getByRole("menuitem", { name: "CSV into this Model…" }).click(),
  ]);
  const csv = '"ID","Type","Name","Documentation","Specialization"\n"csv-1","BusinessActor","Imported Actor","",""\n"","BusinessRole","Imported Role","",""\n';
  await chooser.setFiles([{ name: "elements.csv", mimeType: "text/csv", buffer: Buffer.from(csv) }]);
  await anna.page.locator("dialog.status-dialog").getByRole("button", { name: "OK" }).click();
  await expect(bob.page.locator("#status")).toContainText("15 elements");
  await expect(bob.page.locator("#tree")).toContainText("Imported Role");

  // Bob runs a script; while it works he and Anna go on.
  await bob.page.click('#bottom-tabs [data-tab="scripts"]');
  await bob.page.fill(
    "#scripts [data-code]",
    `console.log("started"); var end = Date.now() + 4000; while (Date.now() < end) {}
     $(".Shop App").first().name = "Shop App (script)"; $(".Imported Actor").first().prop("seen", "yes");`,
  );
  await bob.page.click("#scripts [data-run]");
  const output = bob.page.locator("#scripts [data-output]");
  await expect(output).toContainText("started");
  await rename(anna.page, "Customer", "Customer (Anna)");
  await expect(node(bob.page, "Customer (Anna)")).toHaveCount(1);
  await expect(output).toContainText("Script finished", { timeout: 20_000 });
  for (const page of [anna.page, bob.page]) {
    await expect(node(page, "Shop App (script)")).toHaveCount(1);
    await expect(node(page, "Customer (Anna)")).toHaveCount(1);
    await expect(page.locator("#sync-status")).toHaveText(/Synced/);
  }
  await anna.page.screenshot({ path: `${SCREENS}/collab-server-08-import-script-anna.png` });
  await bob.page.screenshot({ path: `${SCREENS}/collab-server-08-import-script-bob.png` });

  // Bob takes back his script, Anna her rename and her import.
  await bob.page.click("#undo");
  await expect(node(anna.page, "Shop App")).toHaveCount(1);
  await expect(node(anna.page, "Customer (Anna)")).toHaveCount(1);
  await anna.page.click("#undo");
  await expect(anna.page.locator("#undo")).toHaveAttribute("title", "Undo Import CSV (Ctrl+Z)");
  await anna.page.click("#undo");
  await expect(bob.page.locator("#status")).toContainText("13 elements");
  await expect(bob.page.locator("#tree")).not.toContainText("Imported");
  await anna.page.click("#redo");
  await expect(bob.page.locator("#status")).toContainText("15 elements");
  await expect(bob.page.locator("#notices .notice")).toHaveCount(0);
  await expect(anna.page.locator("#notices .notice")).toHaveCount(0);
  await anna.context.close();
  await bob.context.close();
});
