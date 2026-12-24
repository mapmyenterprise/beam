// jArchi scripts in Beam. The oracle: tests/jarchi-oracle/*.ajs were run in real Archi
// (tests/fixtures/jarchi/<name>.out.txt + <name>.archimate); the same scripts run here through
// the real UI (folder upload, worker, console panel) and must print the same OUT| lines and save
// the same model (attribute order and newly generated ids aside).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";
import { unzip } from "./unzip";

const SCREENS = "test-results/screens";
const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const ORACLE = path.join(ROOT, "tests/jarchi-oracle");
const EXPECTED = path.join(ROOT, "tests/fixtures/jarchi");

async function loadSample(page: Page) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.click("#sample");
  await expect(page.locator("#status")).toContainText("Fixture Basic — 13 elements, 9 relationships, 2 views");
  await page.click('#bottom-tabs [data-tab="scripts"]');
}

const output = (page: Page) => page.locator("#scripts [data-output]");

async function runAndWait(page: Page) {
  const before = await output(page).locator(".line").count();
  await page.click("#scripts [data-run]");
  await expect(
    output(page)
      .locator(".line.info")
      .nth(before === 0 ? 1 : await output(page).locator(".line.info").count()),
  )
    .toBeVisible({ timeout: 20000 })
    .catch(() => {});
  await expect(
    output(page)
      .locator(".line", { hasText: /^Script (finished|stopped)/ })
      .last(),
  ).toBeVisible({ timeout: 20000 });
}

test("run a script: console output, model change is one undo step", async ({ page }) => {
  await loadSample(page);
  await page.fill(
    "#scripts [data-code]",
    `var n = 0;
$("business-actor").each(function (a) { console.log("actor " + a.name); n++; });
var app = model.createElement("application-component", "From Script");
var v = $(".Main View").first();
v.add(app, 900, 300, -1, -1);
console.log("done", n);`,
  );
  await runAndWait(page);
  await expect(output(page)).toContainText("actor Customer");
  await expect(output(page)).toContainText("done 1");
  await expect(page.locator("#status")).toContainText("14 elements");
  await expect(page.locator('svg g.node[data-name="From Script"]')).toHaveCount(1);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Script (Ctrl+Z)");
  await page.screenshot({ path: `${SCREENS}/30-script-console.png` });
  await page.click("#undo");
  await expect(page.locator("#status")).toContainText("13 elements");
});

test("script errors are reported; edits before the error stay (as in jArchi)", async ({ page }) => {
  await loadSample(page);
  await page.fill(
    "#scripts [data-code]",
    `model.createElement("goal", "Before");\nmodel.createRelationship("composition-relationship", "", $(".Customer").first(), $(".Grow Revenue").first());`,
  );
  await runAndWait(page);
  await expect(output(page)).toContainText("Invalid relationship of type composition-relationship");
  await expect(page.locator("#status")).toContainText("14 elements");
});

/** Keeps the script at work long enough for an edit. */
const BUSY = `console.log("started"); var end = Date.now() + 2500; while (Date.now() < end) {}`;

test("edits made while a script runs stay; what it changed on a deleted object is left out (story 50)", async ({ page }) => {
  await loadSample(page);
  await page.fill(
    "#scripts [data-code]",
    `${BUSY}
     $(".Customer").first().name = "Scripted";
     model.createRelationship("association-relationship", "", $(".Scripted").first(), model.createElement("goal", "Wish"));
     $(".Order").first().prop("seen", "yes");`,
  );
  await page.click("#scripts [data-run]");
  await expect(output(page)).toContainText("started");
  await page.locator('svg g.node[data-name="Customer"]').click();
  page.once("dialog", (d) => void d.accept());
  await page.click("#delete-model");
  await expect(page.locator("#status")).toContainText("12 elements");
  await expect(output(page)).not.toContainText("Script finished");
  await expect(output(page)).toContainText("2 objects were left out", { timeout: 20_000 });
  await expect(page.locator("#status")).toContainText("13 elements");
  await expect(page.locator("#tree")).toContainText("Wish");
  await expect(page.locator("#tree")).not.toContainText("Scripted");
  // The message is not cut off at the side.
  expect(await output(page).evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);
  await page.screenshot({ path: `${SCREENS}/30b-script-left-out.png` });

  // One undo step, and the user's own before it; then both again.
  await page.click("#undo");
  await expect(page.locator("#status")).toContainText("12 elements");
  await page.click("#undo");
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships");
  await expect(page.locator('svg g.node[data-name="Customer"]')).toHaveCount(1);
  await page.click("#redo");
  await expect(page.locator("#redo")).toHaveAttribute("title", "Redo Script (Ctrl+Y)");
  await page.click("#redo");
  await expect(page.locator("#tree")).toContainText("Wish");

  // The history shows what the run changed, not just that it ran.
  await page.locator("#tree .item", { hasText: /^Order$/ }).click();
  await page.click('#bottom-tabs [data-tab="history"]');
  await expect(page.locator("#history .hist-entry").first()).toContainText("Script");
  await expect(page.locator("#history")).toContainText("seen");
});

test("a stopped script changes nothing, and what a script sends itself is checked (story 50)", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await loadSample(page);
  await page.fill("#scripts [data-code]", `model.createElement("goal", "Never"); ${BUSY}`);
  await page.click("#scripts [data-run]");
  await expect(output(page)).toContainText("started");
  await page.click("#scripts [data-stop]");
  await expect(output(page)).toContainText("Script stopped; the model is unchanged.");
  await expect(page.locator("#undo")).toBeDisabled();

  // Messages that are none are passed over; changes no script can make are refused as a whole.
  const forged = { type: "done", ok: true, saves: [], saved: false, files: [] };
  const ops = [
    { op: "setPurpose", purpose: "Never" },
    { op: "setModelVersion", version: "0" },
  ];
  for (const changes of ["{", JSON.stringify({ ops, before: [] })]) {
    await page.click("#scripts [data-clear]");
    await page.fill(
      "#scripts [data-code]",
      `for (var m of [null, 7, "done", {}, { type: "done" }, { type: "console", kind: "x", text: {} }, { type: "done", ok: true, changes: 5, saves: 1 }]) self.postMessage(m);
       self.postMessage(${JSON.stringify({ ...forged, changes })});`,
    );
    await page.click("#scripts [data-run]");
    await expect(output(page)).toContainText("The script's changes were not taken over: Beam cannot take this change", { timeout: 20_000 });
    await expect(page.locator("#undo")).toBeDisabled();
  }
  await expect(page.locator("#status")).toContainText("13 elements, 9 relationships, 2 views");
  expect(errors).toEqual([]);
});

test("beam.query, Beam's own: rows with jArchi objects, errors with their place", async ({ page }) => {
  await loadSample(page);
  await page.fill(
    "#scripts [data-code]",
    `model.createElement("business-actor", "New");
var rows = beam.query('MATCH (a:BusinessActor) OPTIONAL MATCH p = (a)-[:Assignment]->(b) RETURN a, b.name AS role, p, collect(b) AS all, size(a.name) AS n');
rows.forEach(function (r) {
  console.log(r.a.type, r.a.name, r.role, r.n, r.all.length, r.p ? r.p.nodes[1].name + "/" + r.p.relationships[0].type : r.p);
});
rows[0].a.name = "Renamed";
console.log($(".Renamed").size());
beam.query("MATCH (a)\\nRETURN a.nam");`,
  );
  await page.click("#scripts [data-run]");
  await expect(output(page)).toContainText("business-actor Customer Buyer 8 1 Buyer/assignment-relationship");
  await expect(output(page)).toContainText("business-actor New null 3 0 null");
  await expect(output(page).locator(".line", { hasText: /^1$/ })).toHaveCount(1);
  await expect(output(page)).toContainText("Error: Query, line 2, column 10:");
  await expect(output(page)).toContainText("Did you mean name?");
});

test("files a script writes are offered after the run: one as it is, several as a ZIP (backlog 121)", async ({ page }) => {
  await loadSample(page);
  await page.locator("#scripts [data-code]").fill('$.fs.writeFile("C:\\\\reports\\\\names.csv", "Käse;1\\n");');
  let [download] = await Promise.all([page.waitForEvent("download"), runAndWait(page)]);
  expect(download.suggestedFilename()).toBe("names.csv");
  expect(fs.readFileSync(await download.path(), "utf8")).toBe("Käse;1\n");
  await expect(output(page)).toContainText("names.csv (8 B)");

  // Written twice: the last content; BASE64 is binary; a path above the folder stays inside the ZIP;
  // what was written before an error is there, as on disk.
  await page.locator("#scripts [data-code]").fill(`
    $.fs.writeFile(__DIR__ + "out/a.txt", "old");
    $.fs.writeFile(__DIR__ + "out/a.txt", "new");
    $.fs.writeFile("../../evil.bin", "AP+A", "BASE64");
    $.fs.writeFile("evil.bin", "x");
    throw new Error("stop here");`);
  [download] = await Promise.all([page.waitForEvent("download"), runAndWait(page)]);
  expect(download.suggestedFilename()).toBe("script-files.zip");
  const files = unzip(fs.readFileSync(await download.path()));
  expect([...files.keys()].sort()).toEqual(["evil (2).bin", "evil.bin", "out/a.txt"]);
  expect(files.get("out/a.txt")!.toString("utf8")).toBe("new");
  expect([...files.get("evil.bin")!]).toEqual([0, 255, 128]);
  await expect(output(page)).toContainText("stop here");
});

test("a script run keeps the model's images: still shown, saved in the archive, and after undo (backlog 44)", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.setInputFiles("#file", path.join(ROOT, "tests/fixtures/expected/specializations.archimate"));
  await expect(page.locator("#status")).toContainText("Fixture Basic");
  await expect(page.locator("svg .figure-image image")).toHaveCount(2);
  await page.click('#bottom-tabs [data-tab="scripts"]');
  await page.fill("#scripts [data-code]", `$(".Customer").first().name = "Client";`);
  await runAndWait(page);
  await expect(page.locator("#undo")).toHaveAttribute("title", "Undo Script (Ctrl+Z)");
  await expect(page.locator('svg g.node[data-name="Client"]')).toHaveCount(1);
  await expect(page.locator("svg .figure-image image")).toHaveCount(2);

  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  const files = unzip(fs.readFileSync(await download.path()));
  expect(files.get("model.xml")?.toString("utf8")).toContain('name="Client"');
  expect([...files.keys()].filter((n) => n.startsWith("images/"))).toHaveLength(2);

  await page.click("#undo");
  await expect(page.locator('svg g.node[data-name="Customer"]')).toHaveCount(1);
  await expect(page.locator("svg .figure-image image")).toHaveCount(2);
});

// ── oracle: same scripts as real Archi ──

function isGenerated(v: string) {
  return /^id-[0-9a-f]{32}$/.test(v);
}

/** XML as a comparable tree: attributes sorted, CRLF → LF, ids not in basic.archimate renamed in order of first appearance. */
function canonical(xml: string, known: Set<string>): string {
  const map = new Map<string, string>();
  const rename = (v: string) =>
    v
      .split(" ")
      .map((t) => (isGenerated(t) && !known.has(t) ? (map.get(t) ?? (map.set(t, `new-${map.size}`), map.get(t)!)) : t))
      .join(" ");
  return (
    xml
      .replace(/\r\n/g, "\n")
      .replace(/<([\w:]+)((?:\s+[\w:]+="[^"]*")*)\s*(\/?)>/g, (_m, name: string, attrs: string, close: string) => {
        const list = [...attrs.matchAll(/([\w:]+)="([^"]*)"/g)].map(([, k, v]) => `${k}="${rename(v)}"`).sort();
        return `<${name}${list.length ? " " + list.join(" ") : ""}${close}>`;
      })
      .replace(/>\s+</g, "><")
      .replace(/></g, ">\n<")
      // Same characters, escaped differently (Archi writes &quot; and a raw >, Beam " and &gt;).
      .replace(/&quot;/g, '"')
      .replace(/&gt;/g, ">")
      .trim()
  );
}

const knownIds = new Set(fs.readFileSync(path.join(ROOT, "tests/fixtures/basic.archimate"), "utf8").match(/id-[0-9a-f]{32}/g) ?? []);

for (const name of ["select", "create", "props", "delete", "errors", "style", "load-exit", "viewpoint"]) {
  const outFile = path.join(EXPECTED, `${name}.out.txt`);
  test(`oracle: ${name}.ajs gives the same output and model as real Archi`, async ({ page }) => {
    test.skip(!fs.existsSync(outFile), "expected output from real Archi not generated yet");
    await loadSample(page);
    // Open the whole oracle folder so load(__DIR__ + "lib/helper.js") works.
    await page.locator("#scripts [data-open-folder]").setInputFiles(ORACLE);
    await page.locator("#scripts [data-script-list]").selectOption({ label: `jarchi-oracle/${name}.ajs` });
    const downloads: import("@playwright/test").Download[] = [];
    page.on("download", (d) => downloads.push(d));
    await runAndWait(page);
    const lines = (await output(page).locator(".line").allTextContents()).filter((l) => l.startsWith("OUT|"));
    const expected = fs.readFileSync(outFile, "utf8").replace(/\r\n/g, "\n").trimEnd().split("\n");
    expect(lines).toEqual(expected);

    const modelFile = path.join(EXPECTED, `${name}.archimate`);
    if (fs.existsSync(modelFile)) {
      await expect.poll(() => downloads.length).toBeGreaterThan(0);
      const got = fs.readFileSync(await downloads[0].path(), "utf8");
      expect(canonical(got, knownIds)).toBe(canonical(fs.readFileSync(modelFile, "utf8"), knownIds));
    }
  });
}
