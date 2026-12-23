// Screenshots for the website (site/): one shared model with two people on it, in English and German.
// Needs `npm run build` and `cargo build -p beam-server`; writes site/img/*.png.
//   node tools/site-shots.mjs
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const repo = fileURLToPath(new URL("../..", import.meta.url));
const url = "http://127.0.0.1:8197";
const out = `${repo}site/img`;
mkdirSync(out, { recursive: true });

const server = spawn(`${repo}target/debug/beam-server${process.platform === "win32" ? ".exe" : ""}`, {
  env: {
    ...process.env,
    BEAM_LISTEN: "127.0.0.1:8197",
    BEAM_STORE: "memory",
    BEAM_DATA_DIR: `${repo}tests/models/site-shots`,
    BEAM_WEB_DIR: `${repo}web/dist`,
    BEAM_COOKIE_SECURE: "false",
    BEAM_ADMIN_USER: "admin",
    BEAM_ADMIN_PASSWORD: "password-for-screenshots",
    BEAM_LOG: "warn",
  },
  stdio: "inherit",
});
const browser = await chromium.launch();
try {
  for (let i = 0; i < 50 && !(await fetch(`${url}/healthz`).catch(() => null))?.ok; i++) await new Promise((r) => setTimeout(r, 200));
  const admin = await browser.newContext();
  const post = async (path, options) => {
    const r = await admin.request.post(url + path, options);
    if (!r.ok()) throw new Error(`${path}: ${r.status()} ${await r.text()}`);
    return r;
  };
  await post("/api/login", { data: { username: "admin", password: "password-for-screenshots" } });
  const people = [
    { username: "anna", name: "Anna Berg", password: "anna-password-1" },
    { username: "bob", name: "Bob Stone", password: "bob-password-1" },
  ];
  for (const p of people) await post("/api/users", { data: p });

  for (const locale of ["en-GB", "de-AT"]) {
    const lang = locale.slice(0, 2);
    const file = readFileSync(`${repo}tests/fixtures/basic.archimate`);
    const { id } = await (await post("/api/models?name=Shop", { data: file, headers: { "Content-Type": "application/octet-stream" } })).json();
    const open = async (p) => {
      await admin.request.put(`${url}/api/models/${id}/grants/${p.username}`, { data: { role: "editor" } });
      const context = await browser.newContext({ locale, viewport: { width: 1600, height: 960 }, deviceScaleFactor: 1.25 });
      await context.request.post(`${url}/api/login`, { data: { username: p.username, password: p.password } });
      const page = await context.newPage();
      await page.goto(`${url}/m/${id}`);
      await page.locator('#canvas svg g.node[data-name="Customer"]').waitFor();
      return page;
    };
    const [anna, bob] = [await open(people[0]), await open(people[1])];
    const node = (page, name) => page.locator(`#canvas svg g.node[data-name="${name}"]`);
    // Both work: Bob has a figure selected, Anna another one and her pointer on the canvas.
    await node(bob, "Shop App").click();
    await node(anna, "Order Service").click();
    const svg = await anna.locator("#canvas svg").boundingBox();
    await anna.mouse.move(svg.x + 600, svg.y + 232);
    await bob.locator("#canvas .presence-pointer").waitFor();
    await bob.mouse.move(800, 950);
    await bob.screenshot({ path: `${out}/together-${lang}.png` });
  }
} finally {
  await browser.close();
  server.kill();
}
