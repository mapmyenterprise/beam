// Shared models in the browser (backlog 19.3) and presence (19.5) against a stand-in server
// (collab-mock.ts): sign-in, the model from the server's snapshot, the connection state in the
// header and the title, reconnect, the people on the model and what they do. Two browsers on the
// real server: collab-server.spec.ts.
import { expect, test, type Page } from "@playwright/test";
import { ANNA, BASIC, ME, MockServer, presence } from "./collab-mock";
import { action, CSV_HEAD, importNow, pickImport, planned, review, text } from "./import-helpers";

const SCREENS = "test-results/screens";
const MAIN_VIEW = "id-6d5cd2f2424a4f7c931760487575e115";
const SECOND_VIEW = "id-f8382f16d3ca4753bb2432190b838787";
const CUSTOMER = "id-50a15649314e4be7a303cc1c540020ab";
const CUSTOMER_FIGURE = "id-84ad6d43d1074faebf554f76ee53059c";
const ORDER_FIGURE = "id-d22ba5bd45af43ffb455214e5ea18ffd";

const syncStatus = (page: Page) => page.locator("#sync-status");

async function openShared(page: Page, server: MockServer) {
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
  await expect(syncStatus(page)).toHaveText(/Synced/);
}

test("a /m/<id> address signs in, opens the model from the server and shows that it is synced", async ({ page }) => {
  const server = new MockServer(page, { signedIn: false });
  await server.install();
  await page.goto(`/m/${server.o.model}`);
  // The sign-in page covers the workbench.
  const login = page.locator("dialog.login-page");
  await expect(login).toBeVisible();
  await expect(login).toContainText("Sign in to open this shared model.");
  await page.fill("#login-user", "peter");
  await page.fill("#login-password", "wrong");
  await page.click("#login-submit");
  await expect(login.locator(".error")).toHaveText("The user name or password is wrong.");
  await page.screenshot({ path: `${SCREENS}/collab-01-login.png` });
  await page.fill("#login-password", "secret");
  await page.click("#login-submit");
  await expect(login).toHaveCount(0);

  // Joined with the protocol's version; the model came as the server's snapshot.
  await expect(syncStatus(page)).toHaveText(/Synced/);
  expect(server.of("join")[0]).toEqual({ type: "join", model: "m-1", protocol: 1, version: null });
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
  await expect(page.locator(`#canvas svg g.node[data-id="${CUSTOMER_FIGURE}"]`)).toBeVisible();
  // The title shows the connection state instead of "unsaved"; the address keeps the model.
  await expect(page).toHaveTitle("Fixture Basic (Synced) — Beam");
  expect(new URL(page.url()).pathname).toBe("/m/m-1");
  await expect(page.locator("#account-menu")).toHaveText("Peter Steinbacher ▾");
  await expect(page.locator("#avatars .avatar.you")).toHaveText("PS");
  // A shared model is not kept in the browser as a working copy.
  await expect(page.locator("#autosave")).toHaveText("");
  // Under /m/<id> every request goes to the app's root: the API at /api/…, the model's socket at
  // /api/models/<id>/ws, the assets through the <base> that index.html sets (not /m/api/…).
  expect(server.requested).toContain("/api/me");
  expect(server.requested).toContain("/api/login");
  expect(server.requested.filter((p) => !p.startsWith("/api/"))).toEqual([]);
  expect(server.misplaced).toEqual([]);
  expect(server.socketPaths).toEqual(["/api/models/m-1/ws"]);
  expect(await page.evaluate(() => document.baseURI)).toBe(new URL("/", page.url()).href);
  await page.screenshot({ path: `${SCREENS}/collab-02-synced.png` });
});

test("the connection drops: offline, then back by itself with the version it had", async ({ page }) => {
  const server = new MockServer(page);
  await openShared(page, server);
  await server.drop();
  await expect(syncStatus(page)).toHaveText(/Offline/);
  await expect(page).toHaveTitle("Fixture Basic (Offline) — Beam");
  await expect(syncStatus(page).locator(".retry")).toBeVisible();
  await page.screenshot({ path: `${SCREENS}/collab-03-offline.png` });
  // The server is back: the client tries again on its own (backoff) and joins at the version it
  // has, so the server answers with a catch-up instead of a snapshot.
  server.offline = false;
  await expect(syncStatus(page)).toHaveText(/Synced/, { timeout: 10_000 });
  const joins = server.of("join").map((j) => j.version);
  expect(joins[0]).toBeNull();
  expect(joins.length).toBeGreaterThan(1);
  expect(joins.slice(1).every((v) => v === 3)).toBe(true);
});

test("a refused connection says why and does not try again", async ({ page }) => {
  const server = new MockServer(page, { model: "m-other" });
  await server.install();
  await page.goto("/m/m-1");
  await expect(syncStatus(page)).toHaveText(/Not connected/);
  await expect(syncStatus(page)).toHaveAttribute("title", "This model is not on the server.");
  await expect(page.locator("#notices .notice")).toContainText("This model is not on the server.");
});

test("presence: avatars, others' selection outlines, their pointer and drag preview, dots next to their views", async ({ page }) => {
  const server = new MockServer(page, { peers: [{ peer: ANNA, presence: presence({ view: MAIN_VIEW, selection: [CUSTOMER_FIGURE] }) }] });
  await openShared(page, server);
  // Anna's avatar after mine; her view gets a dot in the model tree.
  await expect(page.locator("#avatars .avatar")).toHaveText(["PS", "AB"]);
  await expect(page.locator("#avatars .avatar").nth(1)).toHaveAttribute("title", "Anna Berg, Editor — on 'Main View'");
  const dot = page.locator(`#tree .item.view[data-id="${MAIN_VIEW}"] .presence-dot`);
  await expect(dot).toHaveCount(1);
  await expect(dot).toHaveCSS("background-color", "rgb(225, 29, 72)");
  // Her selection is outlined in her colour, with her name.
  const outline = page.locator(`#canvas g.presence-layer .presence-outline[data-id="${CUSTOMER_FIGURE}"]`);
  await expect(outline).toHaveAttribute("stroke", ANNA.color);
  await expect(page.locator("#canvas g.presence-layer .presence-tag").first()).toHaveText("Anna Berg");

  // She selects Customer in the tree (the concept), points and drags Order.
  server.send({
    type: "presence",
    session: ANNA.session,
    presence: presence({ view: MAIN_VIEW, selection: [CUSTOMER], pointer: [420, 260], dragging: { ids: [ORDER_FIGURE], dx: 60, dy: 40 } }),
  });
  await expect(page.locator(`#canvas .presence-outline[data-id="${CUSTOMER_FIGURE}"]`)).toHaveCount(1);
  await expect(page.locator(`#canvas .presence-pointer[data-session="${ANNA.session}"]`)).toHaveCount(1);
  const ghost = page.locator(`#canvas .presence-drag[data-id="${ORDER_FIGURE}"]`);
  await expect(ghost).toHaveCount(1);
  const [x, y, w, h] = (await page.locator(`#canvas g.node[data-id="${ORDER_FIGURE}"]`).getAttribute("data-bounds"))!.split(" ").map(Number);
  expect(await ghost.evaluate((r) => ["x", "y", "width", "height"].map((a) => Number(r.getAttribute(a))))).toEqual([x + 60, y + 40, w, h]);
  // The presence survives a redraw of the canvas (selecting a figure draws the view again).
  await page.locator(`#canvas svg g.node[data-id="${ORDER_FIGURE}"]`).click();
  await expect(page.locator(`#canvas svg .selection`).first()).toBeVisible();
  await expect(ghost).toHaveCount(1);
  await expect(page.locator(`#canvas .presence-outline[data-id="${CUSTOMER_FIGURE}"]`)).toHaveCount(1);
  await page.screenshot({ path: `${SCREENS}/collab-04-presence.png` });

  // She moves to the other view: the outlines go, the dot moves.
  server.send({ type: "presence", session: ANNA.session, presence: presence({ view: SECOND_VIEW }) });
  await expect(page.locator("#canvas .presence-outline")).toHaveCount(0);
  await expect(page.locator(`#tree .item.view[data-id="${SECOND_VIEW}"] .presence-dot`)).toHaveCount(1);
  await expect(page.locator(`#tree .item.view[data-id="${MAIN_VIEW}"] .presence-dot`)).toHaveCount(0);
  // A click on her avatar opens her view.
  await page.locator("#avatars .avatar").nth(1).click();
  await expect(page.locator("#tree .item.view.active")).toHaveAttribute("data-id", SECOND_VIEW);

  // She leaves.
  server.send({ type: "peerLeft", session: ANNA.session });
  await expect(page.locator("#avatars .avatar")).toHaveText(["PS"]);
  await expect(page.locator("#tree .presence-dot")).toHaveCount(0);
});

test("this window's presence: view and selection, pointer at most about ten times a second", async ({ page }) => {
  const server = new MockServer(page);
  await openShared(page, server);
  await expect.poll(() => server.of("presence").at(-1)?.presence.view).toBe(MAIN_VIEW);
  await page.locator(`#canvas svg g.node[data-id="${CUSTOMER_FIGURE}"]`).click();
  await expect.poll(() => server.of("presence").at(-1)?.presence.selection).toEqual([CUSTOMER_FIGURE]);

  // A second of pointer moves over the canvas.
  const before = server.of("presence").length;
  const box = (await page.locator("#canvas").boundingBox())!;
  const start = Date.now();
  for (let i = 0; Date.now() - start < 1000; i++) await page.mouse.move(box.x + 300 + (i % 200), box.y + 300);
  await page.waitForTimeout(150);
  const sent = server.of("presence").slice(before);
  expect(sent.length).toBeGreaterThan(3);
  expect(sent.length).toBeLessThanOrEqual(13);
  expect(sent.at(-1)!.presence.pointer).not.toBeNull();

  // Not shown to others when switched off in the account menu.
  await page.click("#account-menu");
  const share = page.getByRole("menuitemcheckbox", { name: "Show My Pointer to Others" });
  await expect(share).toHaveAttribute("aria-checked", "true");
  await share.click();
  await expect.poll(() => server.of("presence").at(-1)?.presence.pointer).toBeNull();
});

test("the account menu lists the shared models; opening a local file leaves the shared model", async ({ page }) => {
  const server = new MockServer(page);
  await page.route(
    (url) => url.pathname === "/api/models",
    (route) =>
      route.fulfill({
        json: [
          { id: "m-1", name: "Fixture Basic", role: "owner", created: Date.parse("2026-12-22T09:30:00Z") },
          { id: "m-2", name: "HR Landscape", role: "viewer", created: Date.parse("2026-12-21T16:00:00Z") },
        ],
      }),
  );
  await openShared(page, server);
  await page.click("#account-menu");
  await page.getByRole("menuitem", { name: "Shared Models…" }).click();
  const list = page.locator("dialog.shared-models");
  await expect(list.locator(".model-row .name")).toHaveText(["Fixture Basic", "HR Landscape"]);
  await expect(list.locator(".model-row.current")).toHaveAttribute("data-id", "m-1");
  await expect(list.locator(".model-row").nth(1).locator(".role")).toHaveText("Viewer");
  await expect(list.locator('[data-action="share"]')).toBeDisabled();
  await page.screenshot({ path: `${SCREENS}/collab-05-shared-models.png` });
  await list.getByRole("button", { name: "Close" }).click();

  // The sample replaces the shared model: the window leaves it and is the local editor again.
  await page.click("#sample");
  await expect(syncStatus(page)).toBeHidden();
  expect(new URL(page.url()).pathname).toBe("/");
  await expect(page).toHaveTitle("basic.archimate — Beam");
  await expect(page.locator("#avatars")).toBeHidden();
  await expect.poll(() => server.sockets.length).toBe(1);
});

test("without a server the local editor is as before: no request to a server, no error in the console", async ({ page }) => {
  // Bug 140: the static app (here vite preview, like the release ZIP on any web server) has no
  // beam-server marker in index.html, so it never asks api/me and logs no 404.
  const asked: string[] = [];
  const errors: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("api/")) asked.push(r.url());
  });
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(e.message));
  // A failed load is logged without its address: name it.
  page.on("response", (r) => {
    if (r.status() >= 400) errors.push(`${r.status()} ${new URL(r.url()).pathname}`);
  });
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await expect(page.locator("#account-menu")).toBeHidden();
  await expect(syncStatus(page)).toBeHidden();
  expect(errors).toEqual([]);
  // A shared address without a server (only a web server that answers every path with index.html
  // gets here) falls back to the local editor and says why, still without asking.
  await page.goto("/m/m-1");
  await expect(page.locator("#notices .notice")).toContainText("there is no Beam server here");
  expect(new URL(page.url()).pathname).toBe("/");
  expect(asked).toEqual([]);
  expect(ME.name).toBe("Peter Steinbacher");
});

test("a script runs while others change the model: both changes are there, the script is one change (story 144)", async ({ page }) => {
  const server = new MockServer(page);
  await openShared(page, server);
  await page.click('#bottom-tabs [data-tab="scripts"]');
  // It keeps running until Anna's change has arrived.
  await page.fill(
    "#scripts [data-code]",
    `console.log("started"); var end = Date.now() + 3000; while (Date.now() < end) {}
     $(".Customer").first().name = "Scripted";`,
  );
  await page.click("#scripts [data-run]");
  const output = page.locator("#scripts [data-output]");
  await expect(output).toContainText("started");
  server.send({
    type: "applied",
    applied: {
      version: 4,
      tx: "tx-anna",
      author: ANNA.user,
      time: Date.now(),
      label: "Rename",
      ops: [{ op: "setName", id: "id-b303bbbee93d49c5ba2003301b5d7325", name: "Order (Anna)" }],
    },
  });
  // Her change shows at once, the script is still at work.
  await expect(page.locator("#tree")).toContainText("Order (Anna)");
  await expect(output).not.toContainText("Script finished");
  await expect(output).toContainText("Script finished", { timeout: 15_000 });
  await expect(output).not.toContainText("left out");
  await expect(page.locator("#tree")).toContainText("Scripted");
  await expect(page.locator("#tree")).toContainText("Order (Anna)");
  await expect.poll(() => server.of("submit").length).toBe(1);
  const [submit] = server.of("submit");
  expect(submit.command).toMatchObject({ type: "applyPatch", label: "Script", patch: { ops: [{ op: "setName", id: CUSTOMER, name: "Scripted" }] } });
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Script (Ctrl+Z)");
  await page.screenshot({ path: `${SCREENS}/collab-08-script.png` });
});

test("what a script changed is left out where someone deleted it meanwhile, and the user is told", async ({ page }) => {
  const server = new MockServer(page);
  await openShared(page, server);
  // A concept without figures or relationships, which Anna can delete with one operation.
  await importNow(page, "CSV into this Model…", text("elements.csv", `${CSV_HEAD}"lonely","BusinessActor","Lonely","",""\n`));
  await expect.poll(() => server.of("submit").length).toBe(1);
  const [imported] = server.of("submit");
  if (imported.command.type !== "applyPatch") throw new Error(imported.command.type);
  const base = { author: ME.user, time: Date.now(), kind: "replace" as const };
  server.send({ type: "ack", applied: { ...base, version: 4, tx: imported.tx, label: "Import CSV", ops: imported.command.patch.ops } });
  await expect(syncStatus(page)).toHaveText(/Synced/);

  await page.click('#bottom-tabs [data-tab="scripts"]');
  await page.fill(
    "#scripts [data-code]",
    `console.log("started"); var end = Date.now() + 3000; while (Date.now() < end) {}
     $(".Lonely").first().name = "L"; $(".Customer").first().name = "Scripted";`,
  );
  await page.click("#scripts [data-run]");
  const output = page.locator("#scripts [data-output]");
  await expect(output).toContainText("started");
  server.send({
    type: "applied",
    applied: { version: 5, tx: "tx-anna", author: ANNA.user, time: Date.now(), label: "Delete", ops: [{ op: "removeItem", id: "lonely" }] },
  });
  await expect(output).toContainText("1 object was left out", { timeout: 15_000 });
  await expect(page.locator("#tree")).toContainText("Scripted");
  await expect.poll(() => server.of("submit").length).toBe(2);
  const script = server.of("submit")[1];
  // The server left out the same: told when it confirms.
  await expect(page.locator("#notices .notice")).toHaveCount(0);
  const ops = [{ op: "setName" as const, id: CUSTOMER, name: "Scripted" }];
  server.send({ type: "ack", applied: { ...base, version: 6, tx: script.tx, label: "Script", ops } });
  await expect(page.locator("#notices .notice")).toContainText("Your script left out 1 object: it, or what it needs, was deleted meanwhile.");
  await page.screenshot({ path: `${SCREENS}/collab-09-left-out.png` });
});

test("an import larger than the server takes is refused before it changes anything", async ({ page }) => {
  const server = new MockServer(page, { maxMessage: 100_000 });
  await openShared(page, server);
  await pickImport(page, "CSV into this Model…", text("elements.csv", `${CSV_HEAD}"big","BusinessActor","Big","${"x".repeat(200_000)}",""\n`));
  await planned(page);
  await action(page, "apply").click();
  await expect(review(page).getByRole("alert")).toContainText("This change is too large for the server (0.2 MB, at most 0.1 MB).");
  await page.screenshot({ path: `${SCREENS}/collab-10-too-large.png` });
  await action(page, "cancel").click();
  await expect(page.locator("#status")).toContainText("13 elements");
  await expect(page.locator("#undo")).toBeDisabled();
  expect(server.of("submit")).toEqual([]);
});

test("the server comes back with an earlier model (a restored backup): the window shows it and says what was lost (story 171)", async ({ page }) => {
  // The model before the restore has an actor and a view that the backup does not have.
  const now = BASIC.toString("utf8")
    .replace('type="business">', 'type="business"><element xsi:type="archimate:BusinessActor" name="Clerk" id="id-clerk"/>')
    .replace('type="diagrams">', 'type="diagrams"><element xsi:type="archimate:ArchimateDiagramModel" name="Newest View" id="id-newest"/>');
  const server = new MockServer(page, { file: Buffer.from(now), version: 7 });
  await server.install();
  await page.goto("/m/m-1");
  await expect(syncStatus(page)).toHaveText(/Synced/);
  const item = (name: string) => page.locator("#tree .item", { hasText: new RegExp(`^${name}$`) });
  const rename = async (from: string, to: string) => {
    await item(from).click();
    const name = page.locator('#inspector [data-field="name"]');
    await name.fill(to);
    await name.press("Enter");
    await expect(item(to)).toHaveCount(1);
  };
  await item("Newest View").click();
  await server.drop();
  await expect(syncStatus(page)).toHaveText(/Offline/);
  await rename("Buyer", "Purchaser");
  await rename("Clerk", "Clerk 2");

  // Restored to an earlier version, and others have gone on to version 9.
  Object.assign(server.o, { file: BASIC, version: 9 });
  server.offline = false;
  await expect.poll(() => server.of("submit").length, { timeout: 15_000 }).toBe(2);
  expect(server.of("join").at(-1)).toMatchObject({ version: 7, mark: "tx-7@1" });
  await expect(item("Purchaser")).toHaveCount(1);
  await expect(item("Clerk 2")).toHaveCount(0);
  await expect(item("Newest View")).toHaveCount(0);
  await expect(page.locator(".editor-pane:not([hidden]) .tab .tab-label", { hasText: "Newest View" })).toHaveCount(0);
  const [purchaser, clerk] = server.of("submit");
  const ops = [{ op: "setName" as const, id: "id-buyer", name: "Purchaser" }];
  if (purchaser.command.type === "rename") ops[0].id = purchaser.command.id;
  server.send({ type: "ack", applied: { version: 10, tx: purchaser.tx, author: ME.user, time: Date.now(), label: "Rename", ops } });
  server.send({ type: "reject", tx: clerk.tx, error: { error: "not-found", id: "id-clerk" } });
  await expect(page.locator("#notices .notice")).toHaveCount(1);
  await expect(page.locator("#notices .notice")).toContainText("was not accepted: it was deleted meanwhile");
  await expect(syncStatus(page)).toHaveText(/Synced/);
  await page.screenshot({ path: `${SCREENS}/collab-11-restored.png` });
});
