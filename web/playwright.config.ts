import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, devices } from "@playwright/test";

// UI tests run against the production build (`npm run build` first; `npm run test:e2e` does both).
// BEAM_PORT moves the preview server off 4173, so several checkouts can run their tests at once.
const port = Number(process.env.BEAM_PORT ?? 4173);

// The two-browser tests of shared models (e2e/collab-server.spec.ts) run against the real Beam
// server: started here when its binary is built (`cargo build -p beam-server`, or BEAM_SERVER_BIN),
// with a memory store and the built web app, on BEAM_SERVER_PORT (8179). Without it they are skipped.
const repo = fileURLToPath(new URL("..", import.meta.url));
const serverBin = process.env.BEAM_SERVER_BIN ?? `${repo}target/debug/beam-server${process.platform === "win32" ? ".exe" : ""}`;
const serverPort = Number(process.env.BEAM_SERVER_PORT ?? 8179);
const withServer = !process.env.BEAM_URL && existsSync(serverBin);
process.env.BEAM_SERVER_URL = withServer ? `http://127.0.0.1:${serverPort}` : "";
const inherited = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));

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
    // Browser storage and what a policy means differ most between engines (backlog 52, 75): the
    // autosave and CSP tests also run in Firefox and WebKit (Safari) when BEAM_ALL_ENGINES is set (CI; `npx playwright install firefox webkit`).
    ...(process.env.BEAM_ALL_ENGINES
      ? ["Desktop Firefox", "Desktop Safari"].map((d) => ({
          name: d === "Desktop Firefox" ? "firefox" : "webkit",
          testMatch: /(autosave|csp)\.spec\.ts/,
          // Firefox on the Windows CI machines sometimes stands still for up to 30 s (dialogs, closing).
          ...(d === "Desktop Firefox" ? { timeout: 90_000, expect: { timeout: 30_000 } } : {}),
          use: { ...devices[d], viewport: { width: 1400, height: 1100 } },
        }))
      : []),
  ],
  webServer: process.env.BEAM_URL
    ? undefined
    : [
        {
          command: `npx vite preview --port ${port} --strictPort`,
          url: `http://localhost:${port}`,
          reuseExistingServer: !process.env.CI,
        },
        ...(withServer
          ? [
              {
                command: `"${serverBin}"`,
                url: `http://127.0.0.1:${serverPort}/healthz`,
                reuseExistingServer: !process.env.CI,
                env: {
                  ...inherited,
                  BEAM_LISTEN: `127.0.0.1:${serverPort}`,
                  BEAM_STORE: "memory",
                  BEAM_DATA_DIR: `${repo}tests/models/beam-server-ui`,
                  BEAM_WEB_DIR: `${repo}web/dist`,
                  // Plain http on 127.0.0.1: the session cookie cannot be `Secure` (`__Host-`) here.
                  BEAM_COOKIE_SECURE: "false",
                  BEAM_ADMIN_USER: "admin",
                  BEAM_ADMIN_PASSWORD: "admin-password-for-ui-tests",
                  BEAM_LOG: "warn",
                },
              },
            ]
          : []),
      ],
});
