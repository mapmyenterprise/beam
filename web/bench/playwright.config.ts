import { defineConfig, devices } from "@playwright/test";

// Browser benchmark (bench/browser.spec.ts) against the production build, like the UI tests.
export default defineConfig({
  testDir: ".",
  testMatch: "browser.spec.ts",
  reporter: [["list"]],
  use: { baseURL: "http://localhost:4173", viewport: { width: 1400, height: 1100 } },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1400, height: 1100 } } }],
  webServer: { command: "npx vite preview --port 4173 --strictPort", url: "http://localhost:4173", reuseExistingServer: true, cwd: ".." },
});
