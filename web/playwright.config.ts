import { defineConfig, devices } from "@playwright/test";

// UI tests run against the production build (`npm run build` first; `npm run test:e2e` does both).
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: [["list"], ["html", { open: "never" }]],
  use: {
    // BEAM_URL points the tests at an already running server (e.g. `vite` dev on 5173) instead.
    baseURL: process.env.BEAM_URL ?? "http://localhost:4173",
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
          use: { ...devices[d], viewport: { width: 1400, height: 1100 } },
        }))
      : []),
  ],
  webServer: process.env.BEAM_URL
    ? undefined
    : {
        command: "npx vite preview --port 4173 --strictPort",
        url: "http://localhost:4173",
        reuseExistingServer: !process.env.CI,
      },
});
