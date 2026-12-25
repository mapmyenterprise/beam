// Accounts and sharing in the browser, against the real `beam-server` (stories 137, 138, 139): an
// administrator creates users, a user changes their own password, a disabled user is signed out, an
// owner makes invite links and other people open them. The server's rules are tested in Rust
// (crates/beam-server/tests/accounts.rs, invites.rs); this checks that the dialogs drive them and
// say the refusals in words. Every test makes its own user names (a run id in them) and never
// touches Anna's or Bob's passwords.
import { readFileSync } from "node:fs";
import { expect, test, type APIRequestContext, type Browser, type BrowserContext, type Page } from "./test";
import { ADMIN, ANNA, SERVER, ensureUsers, newSharedModel, signIn } from "./server";

const SCREENS = "test-results/screens";
const RUN = Date.now().toString(36);
const PASSWORD = "first-password-1";

test.skip(!SERVER, "beam-server is not built (cargo build -p beam-server)");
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

/** A new account made through the REST API; the user name has this run's id in it. */
async function makeUser(name: string, options: { admin?: boolean } = {}) {
  const username = `${name}-${RUN}`;
  const r = await admin.post(`${SERVER}/api/users`, { data: { username, password: PASSWORD, name: `${name} ${RUN}`, admin: options.admin ?? false } });
  expect(r.status()).toBe(201);
  return { username, password: PASSWORD, name: `${name} ${RUN}` };
}

/** A browser context and a page on the app's start page, signed in through the API. */
async function windowFor(browser: Browser, user: { username: string; password: string } | null, path = "/"): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1400, height: 1100 } });
  if (user) await signIn(context.request, user);
  const page = await context.newPage();
  await page.goto(`${SERVER}${path}`);
  return { context, page };
}

/** Choose `label` in the account menu. */
async function accountMenu(page: Page, label: string) {
  await page.click("#account-menu");
  await page.locator('.menu [role="menuitem"]', { hasText: label }).click();
}

async function signInInPage(page: Page, user: { username: string; password: string }) {
  await page.fill("#login-user", user.username);
  await page.fill("#login-password", user.password);
  await page.click("#login-submit");
}

test("a user exports their own data, an administrator that of a user (76)", async ({ browser }) => {
  const erin = await makeUser("erin");
  const mine = await windowFor(browser, erin);
  let download = mine.page.waitForEvent("download");
  await accountMenu(mine.page, "Export My Data");
  const file = await download;
  expect(file.suggestedFilename()).toBe(`beam-data-${erin.username}.json`);
  const data = JSON.parse(readFileSync(await file.path(), "utf8")) as { account: { name: string }; auditLog: { event: string }[] };
  expect(data.account.name).toBe(erin.name);
  expect(data.auditLog.map((e) => e.event)).toEqual(["signIn", "userCreated"]);
  await mine.page.click("#account-menu");
  await mine.page.screenshot({ path: `${SCREENS}/privacy-menu.png` });
  await mine.context.close();

  const a = await windowFor(browser, ADMIN);
  await accountMenu(a.page, "Users…");
  const dlg = a.page.locator("dialog.users");
  download = a.page.waitForEvent("download");
  await dlg.locator(`tr[data-user="${erin.username}"]`).getByRole("button", { name: "Export Data" }).click();
  expect((await download).suggestedFilename()).toBe(`beam-data-${erin.username}.json`);
  await expect(dlg.getByRole("status")).toContainText(`The data of ${erin.name} was exported.`);
  await a.page.screenshot({ path: `${SCREENS}/privacy-users.png` });
  await dlg.getByRole("button", { name: "Close" }).click();
  await accountMenu(a.page, "Audit Log…");
  // The tests beside this one fill the first page of the log.
  await a.page.locator("dialog.audit").getByRole("combobox", { name: "User", exact: true }).selectOption({ label: erin.name });
  const log = a.page.locator("dialog.audit tbody tr");
  await expect(log).toHaveCount(4);
  await expect(log.first()).toContainText(`Exported the data of ${erin.name}`);
  await expect(log.nth(1)).toContainText("Exported the own data");
  await a.context.close();
});

test("an administrator creates a user, who signs in and changes the password (137, 138)", async ({ browser }) => {
  const a = await windowFor(browser, ADMIN);
  await expect(a.page.locator("#account-menu")).toContainText("admin");
  await accountMenu(a.page, "Users…");
  const dlg = a.page.locator("dialog.users");
  await expect(dlg.locator("tbody tr[data-user='admin']")).toHaveCount(1);
  await expect(dlg.locator("tbody tr[data-user='admin'] .you")).toBeVisible();
  // Not for the own account: no reset (that is Change Password), no disable, no delete.
  await expect(dlg.locator("tbody tr[data-user='admin'] button", { hasText: "Reset Password…" })).toHaveCount(0);
  await expect(dlg.locator("tbody tr[data-user='admin'] button", { hasText: "Delete…" })).toBeDisabled();

  const name = `erika-${RUN}`;
  await dlg.getByLabel("User name", { exact: true }).last().fill(name);
  await dlg.getByLabel("Display name").fill("Erika Muster");
  await dlg.getByLabel("Initial password").fill(PASSWORD);
  await dlg.getByRole("button", { name: "Create User" }).click();
  const row = dlg.locator(`tbody tr[data-user='${name}']`);
  await expect(row).toHaveCount(1);
  await expect(row).toContainText("Erika Muster");
  await expect(row).toContainText("never");
  await expect(row).toContainText("Active");
  // The same name again, and a password that is too short, are said in words.
  await dlg.getByLabel("User name", { exact: true }).last().fill(name);
  await dlg.getByLabel("Initial password").fill(PASSWORD);
  await dlg.getByRole("button", { name: "Create User" }).click();
  await expect(dlg.getByRole("alert")).toHaveText("A user with this name exists already.");
  await dlg.getByLabel("User name", { exact: true }).last().fill(`${name}-2`);
  await dlg.getByLabel("Initial password").evaluate((i: HTMLInputElement) => {
    i.removeAttribute("minlength");
    i.value = "short";
  });
  await dlg.getByRole("button", { name: "Create User" }).click();
  await expect(dlg.getByRole("alert")).toHaveText("The password needs at least 8 characters.");
  await dlg.getByLabel("Initial password").fill("");
  await a.page.screenshot({ path: `${SCREENS}/137-users.png` });
  await dlg.getByRole("button", { name: "Close" }).click();
  await expect(a.page.locator("dialog.users")).toHaveCount(0);

  // Erika signs in with the initial password in the page, and changes it.
  const e = await windowFor(browser, null);
  await accountMenu(e.page, "Sign In…");
  await signInInPage(e.page, { username: name, password: PASSWORD });
  await expect(e.page.locator("#account-menu")).toContainText("Erika Muster");
  await e.page.click("#account-menu");
  await expect(e.page.locator('.menu [role="menuitem"]', { hasText: "Users…" })).toHaveCount(0);
  await e.page.locator('.menu [role="menuitem"]', { hasText: "Change Password…" }).click();
  const pw = e.page.locator("dialog.pw-dialog");
  // Keyboard users find the fields by their labels; the focus starts in the first one.
  await expect(pw.getByLabel("Current password")).toBeFocused();
  await pw.getByLabel("Current password").fill("not-my-password");
  await pw.getByLabel("New password", { exact: true }).fill("second-password-2");
  await pw.getByLabel("New password again").fill("another-password-3");
  await pw.getByRole("button", { name: "Change Password" }).click();
  await expect(pw.getByRole("alert")).toHaveText("The two new passwords are not the same.");
  await pw.getByLabel("New password again").fill("second-password-2");
  await pw.getByRole("button", { name: "Change Password" }).click();
  await expect(pw.getByRole("alert")).toHaveText("The current password is wrong.");
  await e.page.screenshot({ path: `${SCREENS}/138-change-password-refused.png` });
  await pw.getByLabel("Current password").fill(PASSWORD);
  await pw.getByRole("button", { name: "Change Password" }).click();
  await expect(pw.getByRole("status")).toHaveText("Your password was changed.");
  await e.page.screenshot({ path: `${SCREENS}/138-change-password.png` });
  await pw.getByRole("button", { name: "Close" }).click();

  // The old password does not work any more, the new one does.
  const old = await e.context.request.post(`${SERVER}/api/login`, { data: { username: name, password: PASSWORD } });
  expect(old.status()).toBe(401);
  const now = await e.context.request.post(`${SERVER}/api/login`, { data: { username: name, password: "second-password-2" } });
  expect(now.ok()).toBe(true);
  await a.context.close();
  await e.context.close();
});

test("a user who is no administrator does not see Users", async ({ browser }) => {
  const a = await windowFor(browser, ANNA);
  await a.page.click("#account-menu");
  await expect(a.page.locator('.menu [role="menuitem"]', { hasText: "Change Password…" })).toHaveCount(1);
  await expect(a.page.locator('.menu [role="menuitem"]', { hasText: "Users…" })).toHaveCount(0);
  // The server says no as well.
  expect((await a.context.request.get(`${SERVER}/api/users`)).status()).toBe(403);
  await a.context.close();
});

test("disable signs the user out; delete asks first; the last administrator stays (137)", async ({ browser }) => {
  const dora = await makeUser("dora");
  const dave = await makeUser("dave");
  const d = await windowFor(browser, dora);
  expect((await d.context.request.get(`${SERVER}/api/me`)).ok()).toBe(true);

  const a = await windowFor(browser, ADMIN);
  await accountMenu(a.page, "Users…");
  const dlg = a.page.locator("dialog.users");
  const row = dlg.locator(`tbody tr[data-user='${dora.username}']`);
  await row.getByRole("button", { name: "Disable" }).click();
  await expect(row).toContainText("Disabled");
  await expect(dlg.getByRole("status")).toContainText("signed out and cannot sign in");
  expect((await d.context.request.get(`${SERVER}/api/me`)).status()).toBe(401);
  expect((await d.context.request.post(`${SERVER}/api/login`, { data: dora })).status()).toBe(401);
  await row.getByRole("button", { name: "Enable" }).click();
  await expect(row).toContainText("Active");
  expect((await d.context.request.post(`${SERVER}/api/login`, { data: dora })).ok()).toBe(true);

  // A password reset signs the user out too.
  await row.getByRole("button", { name: "Reset Password…" }).click();
  const reset = a.page.locator("dialog.pw-dialog");
  await expect(reset.getByLabel("New password")).toBeFocused();
  await reset.getByLabel("New password").fill("reset-password-9");
  await reset.getByRole("button", { name: "Reset Password" }).click();
  await expect(dlg.getByRole("status")).toContainText("has a new password");
  expect((await d.context.request.get(`${SERVER}/api/me`)).status()).toBe(401);
  expect((await d.context.request.post(`${SERVER}/api/login`, { data: { username: dora.username, password: "reset-password-9" } })).ok()).toBe(true);

  // Grant and revoke admin.
  const admins = row.getByRole("checkbox");
  await admins.check();
  await expect(dlg.getByRole("status")).toContainText("is an administrator now");
  await admins.uncheck();
  await expect(dlg.getByRole("status")).toContainText("is no administrator any more");

  // Delete: an app dialog first, which says what stays.
  const daveRow = dlg.locator(`tbody tr[data-user='${dave.username}']`);
  await daveRow.getByRole("button", { name: "Delete…" }).click();
  const confirm = a.page.locator("dialog.confirm");
  await expect(confirm).toContainText("Former user #n");
  await a.page.screenshot({ path: `${SCREENS}/137-delete-confirm.png` });
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(daveRow).toHaveCount(1);
  await daveRow.getByRole("button", { name: "Delete…" }).click();
  await a.page.locator("dialog.confirm").getByRole("button", { name: "Delete User" }).click();
  await expect(daveRow).toHaveCount(0);

  // The only administrator cannot give up the role: said in words, the box stays checked.
  const own = dlg.locator("tbody tr[data-user='admin']").getByRole("checkbox");
  await own.uncheck();
  await expect(dlg.getByRole("status")).toHaveText("The server keeps at least one administrator. Make someone else an administrator first.");
  await expect(dlg.locator("tbody tr[data-user='admin']").getByRole("checkbox")).toBeChecked();
  await a.context.close();
  await d.context.close();
});

test("an owner shares by invite link: signed-out guest, role, used and revoked links (139)", async ({ browser }) => {
  const guest = await makeUser("gast");
  const second = await makeUser("zweit");
  const third = await makeUser("dritt");
  const id = await newSharedModel(admin, `Invite ${RUN}`);

  // The owner (the administrator owns what they upload) opens Share in the list of shared models.
  const o = await windowFor(browser, ADMIN);
  await accountMenu(o.page, "Shared Models…");
  const list = o.page.locator("dialog.shared-models");
  await list.locator(`.model-row[data-id="${id}"] button[data-action="share-model"]`).click();
  const share = o.page.locator("dialog.share");
  await expect(share.locator(".person")).toHaveCount(3);
  await expect(share.locator(".person[data-user='anna'] select")).toHaveValue("editor");
  // Defaults: 7 days, one person.
  await expect(share.getByLabel("Valid for (days)")).toHaveValue("7");
  await expect(share.getByLabel("Can be used by")).toHaveValue("once");
  await share.locator("#invite-role").selectOption("viewer");
  await share.getByRole("button", { name: "Create Link" }).click();
  const link = await share.locator("#invite-link").inputValue();
  expect(link).toMatch(new RegExp(`^${SERVER}/m/${id}#invite=[0-9a-f]{64}$`));
  await expect(share.locator(".fresh-link")).toContainText("only time it is shown");
  await expect(share.locator(".link-row")).toHaveCount(1);
  await expect(share.locator(".link-row")).toContainText("Viewer");
  await o.context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await share.locator("#invite-link-copy").click();
  await expect(share.locator(".fresh-link")).toContainText("Copied.");
  expect(await o.page.evaluate(() => navigator.clipboard.readText())).toBe(link);
  await o.page.screenshot({ path: `${SCREENS}/139-share.png` });
  const token = link.split("#invite=")[1];

  // The guest opens the link while signed out: sign in first, then the model with the role.
  const g = await windowFor(browser, null, "/");
  const logged: string[] = [];
  g.page.on("console", (m) => logged.push(m.text()));
  await g.page.goto(link);
  await expect(g.page.locator("dialog.login-page")).toContainText("Sign in to accept the invitation");
  await g.page.screenshot({ path: `${SCREENS}/139-invite-login.png` });
  await signInInPage(g.page, guest);
  await expect(g.page.locator("#sync-status")).toHaveText(/Synced/, { timeout: 15_000 });
  await expect(g.page.locator("#status")).toContainText("13 elements");
  expect(g.page.url()).toBe(`${SERVER}/m/${id}`);
  expect(await g.page.evaluate(() => location.hash)).toBe("");
  const role = (await (await g.context.request.get(`${SERVER}/api/models`)).json()) as { id: string; role: string }[];
  expect(role.find((m) => m.id === id)?.role).toBe("viewer");
  // The token is nowhere in the page's storage or console.
  const stored = await g.page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }]));
  expect(stored).not.toContain(token);
  expect(logged.join("\n")).not.toContain(token);
  await g.page.screenshot({ path: `${SCREENS}/139-invite-opened.png` });

  // The owner sees who has the model now and changes the role; the link is used up.
  await share.getByRole("button", { name: "Close" }).click();
  await list.locator(`.model-row[data-id="${id}"] button[data-action="share-model"]`).click();
  const again = o.page.locator("dialog.share");
  await expect(again.locator(`.person[data-user='${guest.username}'] select`)).toHaveValue("viewer");
  await expect(again.locator(".link-row")).toHaveCount(0);
  await again.locator(`.person[data-user='${guest.username}'] select`).selectOption("editor");
  await expect(again.locator("p.note").first()).toContainText("is Editor now");
  await expect
    .poll(async () => ((await (await g.context.request.get(`${SERVER}/api/models`)).json()) as { id: string; role: string }[]).find((m) => m.id === id)?.role)
    .toBe("editor");

  // A used link says so.
  const s = await windowFor(browser, second, `/m/${id}#invite=${token}`);
  await expect(s.page.locator("#notices .notice")).toContainText("already used");
  expect(s.page.url()).toBe(`${SERVER}/`);
  await s.page.screenshot({ path: `${SCREENS}/139-invite-used.png` });
  await s.context.close();

  // A revoked link says so.
  await again.getByLabel("Valid for (days)").fill("3");
  await again.getByLabel("Can be used by").selectOption("many");
  await again.locator("#invite-role").selectOption("editor");
  await again.getByRole("button", { name: "Create Link" }).click();
  const revokedLink = await again.locator("#invite-link").inputValue();
  await expect(again.locator(".link-row")).toContainText("0 used");
  await again.locator(".link-row").getByRole("button", { name: "Revoke" }).click();
  await expect(again.locator(".link-row")).toHaveCount(0);
  const r = await windowFor(browser, third, new URL(revokedLink).pathname + new URL(revokedLink).hash);
  await expect(r.page.locator("#notices .notice")).toContainText("not valid");
  await r.page.screenshot({ path: `${SCREENS}/139-invite-revoked.png` });
  await r.context.close();

  // Remove the guest: gone from the list and from the model.
  await again.locator(`.person[data-user='${guest.username}']`).getByRole("button", { name: "Remove" }).click();
  await expect(again.locator(`.person[data-user='${guest.username}']`)).toHaveCount(0);
  await expect
    .poll(async () => ((await (await g.context.request.get(`${SERVER}/api/models`)).json()) as { id: string }[]).some((m) => m.id === id))
    .toBe(false);
  await g.context.close();
  await o.context.close();
});
