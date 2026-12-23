import { defineConfig, devices } from "@playwright/test";

// UI tests run against the production build (`npm run build` first; `npm run test:e2e` does both).
// BEAM_PORT moves the preview server off 4173, so several checkouts can run their tests at once.
const port = Number(process.env.BEAM_PORT ?? 4173);

export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: [["list"], ["html", { open: "never" }]],
  use: {
    // BEAM_URL points the tests at an already running server (e.g. `vite` dev on 5173) instead.
    baseURL: process.env.BEAM_URL ?? `http://localhost:${port}`,
    viewport: { width: 1400, height: 1100 },
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1400, height: 1100 } } },
    // Browser storage differs most between engines (backlog 52): the autosave tests also run in
    // Firefox and WebKit (Safari) when BEAM_ALL_ENGINES is set (CI; `npx playwright install firefox webkit`).
    ...(process.env.BEAM_ALL_ENGINES
      ? ["Desktop Firefox", "Desktop Safari"].map((d) => ({
          name: d === "Desktop Firefox" ? "firefox" : "webkit",
          testMatch: /autosave\.spec\.ts/,
          // Firefox on the Windows CI machines sometimes stands still for up to 30 s (dialogs, closing).
          ...(d === "Desktop Firefox" ? { timeout: 90_000 } : {}),
          use: { ...devices[d], viewport: { width: 1400, height: 1100 } },
        }))
      : []),
  ],
  webServer: process.env.BEAM_URL
    ? undefined
    : {
        command: `npx vite preview --port ${port} --strictPort`,
        url: `http://localhost:${port}`,
        reuseExistingServer: !process.env.CI,
      },
});
