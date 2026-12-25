// `test` for every spec (story 75): Beam's pages run under their Content Security Policy, and a test
// in which anything goes against it fails. ESLint keeps the specs from importing Playwright's own.
import { expect, test as base, type BrowserContext } from "@playwright/test";

export { expect };
export type { APIRequestContext, Browser, BrowserContext, Locator, Page, WebSocketRoute } from "@playwright/test";

export const test = base.extend<{ policy: { violations: string[] } }>({
  policy: [
    async ({ browser }, use) => {
      const violations: string[] = [];
      // Also the contexts a test makes itself (two users, two windows).
      const newContext = browser.newContext.bind(browser);
      browser.newContext = async (...options) => {
        const context: BrowserContext = await newContext(...options);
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
