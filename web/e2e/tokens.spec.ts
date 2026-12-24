// "Access Tokens…" against the real `beam-server` (story 65): make a token, see it once, use it with
// the REST API, revoke it. The server's rules are tested in Rust (crates/beam-server/tests/v1.rs).
import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import { ADMIN, SERVER, newSharedModel, signIn } from "./server";

const SCREENS = "test-results/screens";
const RUN = Date.now().toString(36);

test.skip(!SERVER, "beam-server is not built (cargo build -p beam-server)");

/** A user of this test's own: a token list is per user, and tests run at the same time. */
async function newUser(admin: APIRequestContext, name: string) {
  const user = { username: `${name}-${RUN}`, password: "first-password-1", name };
  const r = await admin.post(`${SERVER}/api/users`, { data: user });
  expect(r.status()).toBe(201);
  return user;
}

async function openTokens(page: Page, label: string) {
  await page.click("#account-menu");
  await page.locator('.menu [role="menuitem"]', { hasText: label }).click();
  return page.locator("dialog.tokens");
}

test("a token is shown once, reads the user's models and stops when it is revoked (65)", async ({ browser, playwright }) => {
  const admin = await playwright.request.newContext();
  await signIn(admin, ADMIN);
  const model = await newSharedModel(admin, `API ${RUN}`);
  const user = await newUser(admin, "tilda");
  await admin.put(`${SERVER}/api/models/${model}/grants/${user.username}`, { data: { role: "viewer" } });

  const context = await browser.newContext({ viewport: { width: 1200, height: 900 } });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await signIn(context.request, user);
  const page = await context.newPage();
  const logged: string[] = [];
  page.on("console", (m) => logged.push(m.text()));
  await page.goto(SERVER);
  let dialog = await openTokens(page, "Access Tokens…");
  await expect(dialog).toContainText("You have no access tokens.");
  await expect(dialog.getByLabel("What it is for")).toBeFocused();
  await expect(dialog.getByLabel("Valid for (days)")).toHaveValue("90");
  // Text from the user is text.
  const name = 'Nightly export <img src=x onerror="document.title=1">';
  await dialog.getByLabel("What it is for").fill(name);
  await dialog.getByLabel("Valid for (days)").fill("30");
  await dialog.getByRole("button", { name: "Create Token" }).click();
  const field = dialog.getByLabel("The access token");
  await expect(field).toHaveValue(/^beam_pat_[0-9a-f]{64}$/);
  const token = await field.inputValue();
  await expect(dialog.locator(".fresh-link")).toContainText("only time the token is shown");
  await dialog.getByRole("button", { name: "Copy" }).click();
  await expect(dialog.locator(".fresh-link")).toContainText("Copied.");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(token);
  const row = dialog.locator(".token-row");
  await expect(row).toHaveCount(1);
  await expect(row.locator(".name")).toHaveText(name);
  await expect(row).toContainText("never used");
  await page.screenshot({ path: `${SCREENS}/65-tokens.png` });

  // Another program, without a cookie.
  const program = await playwright.request.newContext({ extraHTTPHeaders: { Authorization: `Bearer ${token}` } });
  const models = await program.get(`${SERVER}/api/v1/models`);
  expect(((await models.json()) as { models: { id: string; role: string }[] }).models).toMatchObject([{ id: model, role: "viewer" }]);

  // Opened again: the token is gone, in the dialog and everywhere else.
  await dialog.getByRole("button", { name: "Close" }).click();
  dialog = await openTokens(page, "Access Tokens…");
  await expect(dialog.locator(".token-row")).toContainText("last used");
  await expect(dialog.locator(".fresh-link")).toBeHidden();
  const kept = await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.documentElement.outerHTML, location.href]));
  expect(kept).not.toContain(token);
  expect(logged.join("\n")).not.toContain(token);

  await dialog.getByRole("button", { name: `Revoke ${name}` }).click();
  await expect(dialog.getByRole("status").last()).toHaveText("The token no longer works.");
  await expect(dialog.locator(".token-row")).toHaveCount(0);
  const refused = await program.get(`${SERVER}/api/v1/models`);
  expect([refused.status(), ((await refused.json()) as { code: string }).code]).toEqual([401, "invalid-token"]);
  await Promise.all([context.close(), program.dispose(), admin.dispose()]);
});

for (const lang of ["en", "de"]) {
  test(`${lang}: the dialog fits a narrow window (65)`, async ({ browser, playwright }) => {
    const admin = await playwright.request.newContext();
    await signIn(admin, ADMIN);
    const user = await newUser(admin, `nora-${lang}`);
    const context = await browser.newContext({ viewport: { width: 420, height: 800 } });
    await context.addInitScript((l) => localStorage.setItem("beam.lang", l), lang);
    await signIn(context.request, user);
    const page = await context.newPage();
    await page.goto(SERVER);
    const dialog = await openTokens(page, lang === "de" ? "Zugriffstoken…" : "Access Tokens…");
    for (const name of ["CI", "A-long-name-without-any-space-".repeat(3)]) {
      await dialog.locator("#token-name").fill(name);
      await dialog.locator("button[type=submit]").click();
      await expect(dialog.locator(".token-row .name", { hasText: name })).toBeVisible();
    }
    expect(await dialog.evaluate((d) => d.scrollWidth - d.clientWidth)).toBeLessThanOrEqual(0);
    await page.screenshot({ path: `${SCREENS}/65-tokens-narrow-${lang}.png` });
    // The change of password says that the tokens end with it.
    await dialog.locator("button.primary").click();
    await openTokens(page, lang === "de" ? "Passwort ändern…" : "Change Password…");
    await expect(page.locator("dialog.pw-dialog")).toContainText(lang === "de" ? "Zugriffstoken" : "access tokens");
    await page.screenshot({ path: `${SCREENS}/65-change-password-${lang}.png` });
    await Promise.all([context.close(), admin.dispose()]);
  });
}
