// Browser benchmark (backlog 80; budgets in docs/requirements/non-functional.md).
//
// Opens the large model that bench/wasm.mjs wrote (bench/out/large.archimate) in the real UI and
// times what a user waits for: opening it (PERF-3), selecting a figure, an edit (rename in the
// inspector), a drag frame (PERF-4) and a graph query (PERF-5). Interaction times come from the browser's own
// measurements: the Event Timing API (input event to the next paint after its handlers, events of
// 16 ms or more) and the Long Animation Frames API (frames of 50 ms or more, which also catches
// work an event schedules for later, such as the inspector's commit on blur). "< 16" means no
// event or frame reached the threshold. Pointer moves are in neither, and a long frame is one of
// 50 ms: a drag's own frames are timed as well (their script and layout).
//
// A budget whose requirement is met with margin is enforced; one that is open, or met too narrowly
// to hold on every run, is reported, not failed. Run: `npm run bench` (WASM benchmark, build, then this file).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FILE = path.join(HERE, "out/large.archimate");
const factor = Number(process.env.BEAM_BUDGET_FACTOR ?? 1);

interface Check {
  id: string;
  what: string;
  ms: number | null;
  budget: number;
  /** Enforced (the requirement is met) or only reported (still open). */
  enforced: boolean;
}

/** Longest event (input to paint) or long frame during `action`; `null` if none reached the thresholds. */
async function slowestEvent(page: Page, action: () => Promise<void>): Promise<number | null> {
  await page.evaluate(() => {
    const w = window as unknown as { __events: number[]; __observer?: PerformanceObserver };
    w.__events = [];
    w.__observer?.disconnect();
    w.__observer = new PerformanceObserver((list) => {
      for (const e of list.getEntries()) w.__events.push(e.duration);
    });
    w.__observer.observe({ type: "event", durationThreshold: 16 } as PerformanceObserverInit);
    w.__observer.observe({ type: "long-animation-frame" });
  });
  await action();
  await page.waitForTimeout(500);
  const events = await page.evaluate(() => (window as unknown as { __events: number[] }).__events);
  return events.length ? Math.max(...events) : null;
}

test("the large model in the browser", async ({ page }) => {
  test.setTimeout(15 * 60_000);
  expect(fs.existsSync(FILE), "run `node bench/wasm.mjs` first").toBe(true);
  const elements = /(\d+) elements/;
  const checks: Check[] = [];

  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  const t0 = Date.now();
  await page.setInputFiles("#file", FILE);
  await expect(page.locator("#status")).toContainText(elements, { timeout: 10 * 60_000 });
  await expect(page.locator("#canvas svg g.node").first()).toBeVisible({ timeout: 10 * 60_000 });
  checks.push({ id: "PERF-3", what: "open the large model (file to tree and first view)", ms: Date.now() - t0, budget: 3000, enforced: false });

  const figure = page.locator("#canvas svg g.node").nth(3);
  checks.push({ id: "PERF-4", what: "select a figure", ms: await slowestEvent(page, () => figure.click()), budget: 50, enforced: false });

  const name = page.locator('#inspector [data-field="name"]');
  checks.push({
    id: "PERF-4",
    what: "edit: rename in the inspector",
    ms: await slowestEvent(page, async () => {
      await name.fill("Renamed in the benchmark");
      await name.press("Enter");
      await expect(page.locator("#undo")).toHaveAttribute("title", /Rename/, { timeout: 300_000 });
    }),
    budget: 100,
    enforced: true,
  });

  const box = (await figure.boundingBox())!;
  // The drag draws in animation frames: time each callback with the layout it causes.
  await page.evaluate(() => {
    const w = window as unknown as { __frames: number[] };
    w.__frames = [];
    const request = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (callback) =>
      request((time) => {
        const start = performance.now();
        callback(time);
        document.querySelector("#canvas svg")?.getBoundingClientRect();
        w.__frames.push(performance.now() - start);
      });
  });
  checks.push({
    id: "PERF-4",
    what: "drag a figure (slowest frame)",
    ms: await slowestEvent(page, async () => {
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await page.mouse.down();
      for (let i = 1; i <= 20; i++) await page.mouse.move(box.x + box.width / 2 + i * 5, box.y + box.height / 2 + i * 3);
    }),
    budget: 16,
    enforced: true,
  });
  const frames = (await page.evaluate(() => (window as unknown as { __frames: number[] }).__frames)).sort((a, b) => a - b);
  expect(frames.length, "the drag drew frames").toBeGreaterThan(5);
  checks.push({ id: "PERF-4", what: "drag a figure (script and layout, median frame)", ms: frames[frames.length >> 1], budget: 16, enforced: true });
  checks.push({ id: "PERF-4", what: "drag a figure (script and layout, slowest frame)", ms: frames[frames.length - 1], budget: 16, enforced: false });
  checks.push({
    id: "PERF-4",
    what: "edit: drop the dragged figure",
    ms: await slowestEvent(page, async () => {
      await page.mouse.up();
      await expect(page.locator("#undo")).toHaveAttribute("title", /Move/, { timeout: 300_000 });
    }),
    budget: 100,
    enforced: true,
  });

  // Autosave (backlog 52): the rename and the move (versions 1 and 2) are kept in the browser
  // within REL-2's 5 s; a reload opens the model again from the working copy.
  const kept = Date.now();
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "2", { timeout: 300_000 });
  checks.push({ id: "REL-2", what: "autosave: the last edit kept in the browser", ms: Date.now() - kept, budget: 5000, enforced: true });
  const t1 = Date.now();
  await page.reload();
  await expect(page.locator("#status")).toHaveText(/^Restored /, { timeout: 10 * 60_000 });
  await expect(page.locator("#canvas svg g.node").first()).toBeVisible({ timeout: 10 * 60_000 });
  checks.push({ id: "PERF-3", what: "reload: the model opened again from autosave", ms: Date.now() - t1, budget: 3000, enforced: true });

  // Graph queries (story 23.2), from Ctrl+Enter to the drawn result: one of PERF-5's in the page, and one
  // that goes on until the step limit, which stops the page the longest.
  await page.click('#bottom-tabs [data-tab="query"]');
  const ask = async (query: string, done: string) => {
    await page.locator("#query textarea").fill(query);
    const ms = await page.evaluate(async () => {
      const panel = document.querySelector("#query")!;
      const start = performance.now();
      panel.querySelector("textarea")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true }));
      const frame = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));
      do await frame();
      while (panel.hasAttribute("aria-busy"));
      await frame();
      return performance.now() - start;
    });
    await expect(page.locator("#query .q-main")).toContainText(done);
    return ms;
  };
  checks.push({
    id: "PERF-5",
    what: "query: 3 hops, two types, as a table",
    ms: await ask("MATCH (a:BusinessActor)-[*1..3]->(b:Requirement) RETURN a, b", " rows, "),
    budget: 500,
    enforced: true,
  });
  checks.push({
    id: "PERF-6",
    what: "query stopped by the step limit",
    ms: await ask("MATCH (a:Element), (b:Element) WHERE (a)--(b) RETURN count(*)", "more than 10000000 steps"),
    budget: 2000,
    enforced: false,
  });

  // Comparing with the state when the model was opened (story 59): the state from the log, the comparison
  // and the drawn list. The rename and the move are the differences.
  await page.click('#bottom-tabs [data-tab="compare"]');
  const comparing = await page.evaluate(async () => {
    const panel = document.querySelector("#compare")!;
    const start = performance.now();
    panel.querySelector<HTMLButtonElement>('[data-action="compare-opened"]')!.click();
    const frame = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));
    do await frame();
    while (panel.hasAttribute("aria-busy"));
    return performance.now() - start;
  });
  await expect(page.locator("#compare .q-status")).toContainText("2 differences");
  checks.push({ id: "PERF-9", what: "compare with the state as opened, listed", ms: comparing, budget: 1000, enforced: true });

  // A release of the large model (story 56): from Create to the list with it, then the list alone.
  await page.click('#bottom-tabs [data-tab="releases"]');
  await page.locator('#releases [data-action="new-release"]').click();
  await page.locator('dialog.release-dialog [name="name"]').fill("Large");
  const releasing = await page.evaluate(async () => {
    const start = performance.now();
    document.querySelector<HTMLButtonElement>("dialog.release-dialog button.primary")!.click();
    while (!document.querySelector("#releases .rel-row")) await new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));
    return performance.now() - start;
  });
  checks.push({ id: "PERF-6", what: "a release kept and listed", ms: releasing, budget: 2000, enforced: false });
  await page.click('#bottom-tabs [data-tab="inspector"]');
  const listing = await slowestEvent(page, () => page.click('#bottom-tabs [data-tab="releases"]'));
  checks.push({ id: "PERF-6", what: "the list of releases shown", ms: listing, budget: 100, enforced: true });

  // The import review (story 61.2): the same file into the open model, which has two changes since, with
  // “Update existing objects”: planned, compared and listed; then a decision about a whole folder.
  await page.click("#import-menu");
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.getByRole("menuitem", { name: "Model into this Model (merge)…" }).click()]);
  await chooser.setFiles(FILE);
  const review = page.locator("dialog.import-review");
  await expect(review).toBeVisible();
  await expect(review).not.toHaveAttribute("aria-busy", "true", { timeout: 60_000 });
  const reviewing = await page.evaluate(async () => {
    const dialog = document.querySelector("dialog.import-review")!;
    const start = performance.now();
    dialog.querySelector<HTMLInputElement>('[data-field="update"]')!.click();
    const frame = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));
    do await frame();
    while (dialog.hasAttribute("aria-busy"));
    return performance.now() - start;
  });
  await expect(review.locator(".imp-sum")).toHaveText("2 of 2 changes are taken");
  checks.push({ id: "PERF-10", what: "import review: planned again and listed", ms: reviewing, budget: 2000, enforced: true });
  const deciding = await slowestEvent(page, () => review.locator(".cmp-box").first().click());
  checks.push({ id: "PERF-10", what: "import review: a decision and what follows from it", ms: deciding, budget: 1000, enforced: false });

  // Merging with a version in which 1 in 100 elements has another name, also the one renamed above (story 177). A worker merges, so
  // what counts is how long the page stands still: once to hand the model over, then to draw.
  page.on("dialog", (d) => void d.accept());
  await review.locator('[data-action="cancel"]').click();
  const other = fs.readFileSync(FILE, "utf8").replace(/name="Element (\d|\d*[1-9]00)"/g, 'name="Theirs $1"');
  await page.click("#import-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "Merge Versions…" }).click();
  const versions = page.locator("dialog.merge-versions");
  await versions.locator('[data-field="other"]').setInputFiles({ name: "theirs.archimate", mimeType: "application/xml", buffer: Buffer.from(other) });
  await versions.locator('[data-field="base"]').selectOption({ index: 1 });
  const merge = page.locator("dialog.merge-review");
  const merging = Date.now();
  const handing = await slowestEvent(page, async () => {
    await versions.locator("button.primary").click();
    await expect(merge.locator(".imp-tabs")).toBeVisible({ timeout: 60_000 });
  });
  console.log(`merge: ${await merge.locator(".imp-tabs").innerText()} after ${Date.now() - merging} ms`);
  checks.push({ id: "PERF-11", what: "merge review: the page stands still at the start", ms: handing, budget: 1000, enforced: false });
  const question = merge.locator('input[type="radio"]').first();
  if (await question.count()) {
    const again = Date.now();
    const answering = await slowestEvent(page, async () => {
      await question.click();
      await page.waitForTimeout(300);
      await expect(merge).not.toHaveAttribute("aria-busy", "true", { timeout: 60_000 });
    });
    console.log(`merge: a decision merged after ${Date.now() - again} ms`);
    checks.push({ id: "PERF-11", what: "merge review: a decision", ms: answering, budget: 100, enforced: false });
  }

  const lines = checks.map((c) => {
    const limit = c.budget * factor;
    const value = c.ms === null ? "< 16 ms" : `${Math.round(c.ms)} ms`;
    const within = c.ms === null || c.ms < limit;
    return {
      ...c,
      within,
      line: `${c.id.padEnd(7)} ${c.what.padEnd(52)} ${value.padStart(9)}  (budget ${limit} ms)${within ? "" : c.enforced ? "  ✗" : "  ✗ open"}`,
    };
  });
  console.log("Browser benchmark:\n" + lines.map((l) => l.line).join("\n"));
  fs.writeFileSync(
    path.join(HERE, "out/browser.json"),
    JSON.stringify(
      { factor, checks: lines.map((l) => ({ id: l.id, what: l.what, ms: l.ms, budget: l.budget, enforced: l.enforced, within: l.within })) },
      null,
      2,
    ),
  );
  for (const l of lines) if (l.enforced) expect(l.within, l.line).toBe(true);
});
