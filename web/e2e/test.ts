// `test` for every spec (story 75): Beam's pages run under their Content Security Policy, and a test
// in which anything goes against it fails. ESLint keeps the specs from importing Playwright's own.
import { expect, test as base, type BrowserContext } from "@playwright/test";

export { expect };
export type { APIRequestContext, Browser, BrowserContext, Locator, Page, WebSocketRoute } from "@playwright/test";

/**
 * `filePickers`: the browser can write into files (story 63). Off, so that Save is a download in every other
 * spec, as in Firefox and Safari: nobody can answer the browser's own dialogs in a test.
 */
export const test = base.extend<{ filePickers: boolean; policy: { violations: string[] } }>({
  filePickers: [false, { option: true }],
  policy: [
    async ({ browser, filePickers }, use) => {
      const violations: string[] = [];
      // Also the contexts a test makes itself (two users, two windows).
      const newContext = browser.newContext.bind(browser);
      browser.newContext = async (...options) => {
        const context: BrowserContext = await newContext(...options);
        if (!filePickers) {
          await context.addInitScript(() => {
            for (const name of ["showOpenFilePicker", "showSaveFilePicker"]) delete (window as unknown as Record<string, unknown>)[name];
          });
        }
        context.on("console", (message) => {
          // Playwright puts a style into every frame before it takes a screenshot; only WebKit reports it.
          const own = message.location().url.endsWith("/script-sandbox.html") && /apply a stylesheet/.test(message.text());
          if (/Content.Security.Policy/i.test(message.text()) && !own) violations.push(message.text());
        });
        return context;
      };
      try {
        await use({ violations });
      } finally {
        browser.newContext = newContext;
      }
      expect(violations, "against the Content Security Policy").toEqual([]);
    },
    { auto: true },
  ],
});
