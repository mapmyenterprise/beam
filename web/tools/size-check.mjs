// Download sizes of the built web app against their budgets (PERF-7, docs/requirements/non-functional.md):
// what the page loads at the start, and SQL, which is loaded with the first SQL query (story 28).
// Runs at the end of `npm run build`; exits with 1 if a budget is missed.
import { readdirSync, readFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

const dist = new URL("../dist/", import.meta.url);
const html = readFileSync(new URL("index.html", dist), "utf8");
const files = readdirSync(new URL("assets/", dist));
const packed = (name) => gzipSync(readFileSync(new URL(name, dist))).length;

const start = ["index.html", ...files.filter((f) => html.includes(f) || f.startsWith("archimate_bg")).map((f) => `assets/${f}`)];
const sql = files.filter((f) => /^sql/.test(f)).map((f) => `assets/${f}`);

let ok = true;
for (const [name, list, least, budget] of [
  ["start", start, 4, 3e6],
  ["SQL, on first use", sql, 2, 1e6],
]) {
  const size = list.reduce((sum, f) => sum + packed(f), 0);
  // Fewer files than expected: the build has other names, and this check would measure nothing.
  const within = size < budget && list.length >= least;
  ok &&= within;
  console.log(`PERF-7, ${name}: ${(size / 1e6).toFixed(2)} MB compressed in ${list.length} files (budget ${budget / 1e6} MB)${within ? "" : "  ✗"}`);
}
if (!ok) process.exit(1);
