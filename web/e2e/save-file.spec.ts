// Save back into the opened file (story 63). The browser's file dialogs are replaced by fakes that give files of
// the origin-private file system: real handles, which are written and kept in IndexedDB like those on the disk.
// What the real dialogs and permissions do can only be tried by hand.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "./test";

const SCREENS = "test-results/screens";
const BASIC = readFileSync(new URL("../../tests/fixtures/basic.archimate", import.meta.url), "utf8")
  .replace(/\r/g, "")
  // Archi and Beam write these two characters differently in a text (story 213).
  .replace("&lt;special> &quot;chars&quot;", '&lt;special&gt; "chars"');

test.use({ filePickers: true });

/** What the fakes answer. */
interface Fakes {
  open: string;
  /** `null`: the user cancels. */
  save: string | null;
  suggested: string | undefined;
  permission: PermissionState;
  asked: number;
}
declare const window: Window & { fakes: Fakes };

test.beforeEach(({ page }) => fake(page));

async function fake(page: Page) {
  page.on("dialog", (d) => void d.accept());
  await page.addInitScript(() => {
    window.fakes = { open: "model.archimate", save: null, suggested: undefined, permission: "granted", asked: 0 };
    const handle = async (name: string, create: boolean) => (await navigator.storage.getDirectory()).getFileHandle(name, { create });
    Object.assign(window, {
      showOpenFilePicker: async () => [await handle(window.fakes.open, false)],
      showSaveFilePicker: async (options: { suggestedName: string }) => {
        window.fakes.suggested = options.suggestedName;
        if (window.fakes.save === null) throw new DOMException("cancelled", "AbortError");
        return handle(window.fakes.save, true);
      },
    });
    Object.assign(FileSystemFileHandle.prototype, {
      requestPermission: async () => {
        window.fakes.asked++;
        return window.fakes.permission;
      },
    });
  });
}

const setFakes = (page: Page, fakes: Partial<Fakes>) => page.evaluate((f) => void Object.assign(window.fakes, f), fakes);

/** Another program writes the file. */
const writeDisk = (page: Page, name: string, content: string | Buffer) =>
  page.evaluate(
    async ([name, bytes]) => {
      const file = await (await navigator.storage.getDirectory()).getFileHandle(name, { create: true });
      const out = await file.createWritable();
      await out.write(new Uint8Array(bytes));
      await out.close();
    },
    [name, [...Buffer.from(content)]] as const,
  );

const readDisk = async (page: Page, name = "model.archimate") =>
  Buffer.from(
    await page.evaluate(async (name) => {
      const file = await (await navigator.storage.getDirectory()).getFileHandle(name);
      return [...new Uint8Array(await (await file.getFile()).arrayBuffer())];
    }, name),
  );
const diskText = async (page: Page, name?: string) => (await readDisk(page, name)).toString("utf8");

const openButton = (page: Page) => page.locator("label", { has: page.locator("#file") });

async function start(page: Page, content = BASIC) {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await writeDisk(page, "model.archimate", content);
  await openButton(page).click();
  await expect(page.locator("#status")).toContainText("13 elements");
}

async function rename(page: Page, from: string, to: string) {
  await page.locator(`#canvas svg g.node[data-name="${from}"]`).click();
  const name = page.locator('#inspector [data-field="name"]');
  await name.fill(to);
  await name.press("Enter");
  await expect(page.locator(`#canvas svg g.node[data-name="${to}"]`)).toHaveCount(1);
}

const isUnsaved = (page: Page) => expect(page).toHaveTitle(/^• /);
const isSaved = (page: Page, name = "model.archimate") => expect(page).toHaveTitle(`${name} — Beam EA`);
const box = (page: Page, kind: "changed" | "failed") => page.locator(`dialog.file-${kind}`);
const press = (page: Page, kind: "changed" | "failed", name: string) => box(page, kind).getByRole("button", { name, exact: true }).click();

/** Lines that are different, as Git would show them. */
function changedLines(before: string, after: string) {
  const [a, b] = [before.split("\n"), after.split("\n")];
  expect(b.length).toBe(a.length);
  return b.filter((line, i) => line !== a[i]);
}

test("Save writes into the opened file, again and again, and changes only what was changed", async ({ page }) => {
  let downloads = 0;
  page.on("download", () => downloads++);
  await start(page);
  await rename(page, "Customer", "Client");
  await isUnsaved(page);
  await page.click("#save");
  await expect(page.locator("#status")).toHaveText("Saved model.archimate");
  await isSaved(page);
  const lines = changedLines(BASIC, await diskText(page));
  expect(lines).toHaveLength(1);
  expect(lines[0]).toContain('name="Client"');

  await rename(page, "Buyer", "Purchaser");
  await page.keyboard.press("Control+s");
  await isSaved(page);
  expect(await diskText(page)).toContain('name="Purchaser"');
  expect(downloads).toBe(0);
});

test("a file with Windows line ends keeps them, and an archive with images stays an archive", async ({ page }) => {
  const windows = BASIC.replace(/\n/g, "\r\n");
  await start(page, windows);
  await rename(page, "Customer", "Client");
  await page.click("#save");
  await isSaved(page);
  expect(changedLines(windows, await diskText(page))).toHaveLength(1);

  await writeDisk(page, "images.archimate", readFileSync(new URL("../../tests/fixtures/expected/figure-images.archimate", import.meta.url)));
  await setFakes(page, { open: "images.archimate" });
  await openButton(page).click();
  await isSaved(page, "images.archimate");
  await page.click("#save");
  await expect(page.locator("#status")).toHaveText("Saved images.archimate");
  expect((await readDisk(page, "images.archimate")).subarray(0, 2).toString()).toBe("PK");
});

test("Save As… asks for a file, and Save goes there from then on; a new model asks at the first Save", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  // Cancelled: nothing is saved.
  await page.click("#export-menu");
  await page.screenshot({ path: `${SCREENS}/save-file-menu.png` });
  await page.locator(".menu button", { hasText: "Save As…" }).click();
  await expect.poll(() => page.evaluate(() => window.fakes.suggested)).toBe("model.archimate");
  await isUnsaved(page);

  await setFakes(page, { save: "copy.archimate" });
  await page.keyboard.press("Control+Shift+S");
  await isSaved(page, "copy.archimate");
  expect(await diskText(page)).toBe(BASIC);
  await setFakes(page, { save: null });
  await rename(page, "Buyer", "Purchaser");
  await page.click("#save");
  await isSaved(page, "copy.archimate");
  expect(await diskText(page, "copy.archimate")).toContain('name="Purchaser"');

  await page.click("#new-model");
  await setFakes(page, { save: "new.archimate" });
  await page.click("#save");
  await isSaved(page, "new.archimate");
  expect(await diskText(page, "new.archimate")).toContain("<archimate:model");
});

test("a file changed by somebody else is not overwritten: cancel, save as another file, or overwrite after a question", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  const theirs = BASIC.replace('name="Buyer"', 'name="Purchaser"');
  await writeDisk(page, "model.archimate", theirs);
  await page.click("#save");
  await expect(box(page, "changed")).toContainText("“model.archimate” was changed outside Beam");
  await page.screenshot({ path: `${SCREENS}/save-file-changed.png` });
  await press(page, "changed", "Cancel");
  await isUnsaved(page);
  expect(await diskText(page)).toBe(theirs);

  await setFakes(page, { save: "mine.archimate" });
  await page.click("#save");
  await press(page, "changed", "Save As…");
  await isSaved(page, "mine.archimate");
  expect(await diskText(page)).toBe(theirs);

  await rename(page, "Client", "Shopper");
  await writeDisk(page, "mine.archimate", theirs);
  await page.click("#save");
  await press(page, "changed", "Overwrite…");
  await isSaved(page, "mine.archimate");
  expect(await diskText(page, "mine.archimate")).toContain('name="Shopper"');
});

test("Merge and Save brings the changes on disk into the model and writes both", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  await writeDisk(page, "model.archimate", BASIC.replace('name="Buyer"', 'name="Purchaser"'));
  await page.click("#save");
  await press(page, "changed", "Merge and Save…");
  const review = page.locator("dialog.merge-review");
  await expect(review).toContainText("model.archimate (on disk)");
  await expect(review).toContainText("the model as last saved");
  await expect(review.locator('[data-action="apply"]')).toBeEnabled();
  await page.screenshot({ path: `${SCREENS}/save-file-merge.png` });
  await review.locator('[data-action="apply"]').click();
  await expect(page.locator("dialog.status-dialog")).toContainText("was merged");
  await isSaved(page);
  const disk = await diskText(page);
  expect(disk).toContain('name="Purchaser"');
  expect(disk).toContain('name="Client"');
});

test("Merge and Save while another merge is open says that nothing was saved", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  const disk = BASIC.replace('name="Buyer"', 'name="Purchaser"');
  await writeDisk(page, "model.archimate", disk);
  // The browser asks for the permission, and meanwhile the user begins a merge.
  await page.evaluate(() => {
    const gate = window as unknown as { allow(): void };
    const answer = new Promise<PermissionState>((resolve) => (gate.allow = () => resolve("granted")));
    Object.assign(FileSystemFileHandle.prototype, { requestPermission: () => answer });
  });
  await page.click("#save");
  await page.click("#import-menu");
  await page.locator(".menu").getByRole("menuitem", { name: "Merge Versions…", exact: true }).click();
  await expect(page.locator("dialog.merge-versions")).toBeVisible();
  await page.evaluate(() => (window as unknown as { allow(): void }).allow());
  await press(page, "changed", "Merge and Save…");
  await expect(page.locator("dialog.error-dialog")).toContainText(
    "Another merge is open. Finish or close it first, then save again. Nothing has been saved yet.",
  );
  await page.locator("dialog.error-dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.locator("dialog.merge-versions")).toBeVisible();
  await isUnsaved(page);
  expect(await diskText(page)).toBe(disk);
});

test("Merge and Save when the file on disk was only written anew", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  await writeDisk(page, "model.archimate", BASIC.replaceAll("    <element", "  <element"));
  await page.click("#save");
  await press(page, "changed", "Merge and Save…");
  await page.locator('dialog.merge-review [data-action="apply"]').click();
  await isSaved(page);
  await expect(page.locator("dialog")).toHaveCount(0);
  expect(await diskText(page)).toContain('name="Client"');
});

test("a change that comes while Beam writes is seen, too", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  await page.evaluate(() => {
    const stream = FileSystemWritableFileStream.prototype as unknown as { write: (data: unknown) => Promise<void> };
    const write = stream.write;
    stream.write = async function (data) {
      stream.write = write;
      await write.call(this, data);
      const file = await (await navigator.storage.getDirectory()).getFileHandle("model.archimate");
      const other = await file.createWritable();
      await other.write("somebody else");
      await other.close();
    };
  });
  await page.click("#save");
  await expect(box(page, "changed")).toBeVisible();
  await isUnsaved(page);
  expect(await diskText(page)).toBe("somebody else");
});

test("a refused permission, a full disk and a missing file: the model stays unsaved and the file as it was", async ({ page }) => {
  await start(page);
  await rename(page, "Customer", "Client");
  await setFakes(page, { permission: "denied" });
  await page.click("#save");
  await expect(box(page, "failed")).toContainText("Beam may not write into this file");
  await page.screenshot({ path: `${SCREENS}/save-file-refused.png` });
  await press(page, "failed", "Cancel");
  await isUnsaved(page);
  expect(await diskText(page)).toBe(BASIC);

  await setFakes(page, { permission: "granted" });
  await page.evaluate(() => {
    const stream = FileSystemWritableFileStream.prototype as unknown as { close: () => Promise<void> };
    const close = stream.close;
    stream.close = () => {
      stream.close = close;
      throw new DOMException("full", "QuotaExceededError");
    };
  });
  await page.click("#save");
  await expect(box(page, "failed")).toContainText("The disk is full");
  await press(page, "failed", "Cancel");
  await isUnsaved(page);
  expect(await diskText(page)).toBe(BASIC);

  await page.evaluate(async () => (await navigator.storage.getDirectory()).removeEntry("model.archimate"));
  await page.click("#save");
  await expect(box(page, "failed")).toContainText("The file is not there any more");
  await isUnsaved(page);
  await setFakes(page, { save: "again.archimate" });
  await press(page, "failed", "Save As…");
  await isSaved(page, "again.archimate");
});

/** How many files IndexedDB keeps a handle of. */
const keptFiles = (page: Page) =>
  page.evaluate(
    () =>
      new Promise<number>((resolve) => {
        const open = indexedDB.open("beam-files");
        open.onsuccess = () => {
          const count = open.result.transaction("files").objectStore("files").count();
          count.onsuccess = () => {
            open.result.close();
            resolve(count.result);
          };
        };
      }),
  );

test("after a reload Save finds its file again and asks for the permission; Clear List… forgets the file", async ({ browser, baseURL }) => {
  // With a profile: Chromium 153 crashes when a private window, which every other test is, reads a file handle
  // from IndexedDB (knowledge/error-log.md).
  const context = await browser.browserType().launchPersistentContext("", { baseURL, viewport: { width: 1400, height: 1100 } });
  const page = await context.newPage();
  await fake(page);
  await start(page);
  await rename(page, "Customer", "Client");
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "1");
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored model.archimate");
  await isUnsaved(page);
  expect(await page.evaluate(() => window.fakes.asked)).toBe(0);
  await page.click("#save");
  await isSaved(page);
  expect(await page.evaluate(() => window.fakes.asked)).toBe(1);
  expect(await diskText(page)).toContain('name="Client"');

  // Changed while the page was closed.
  await rename(page, "Client", "Shopper");
  await expect(page.locator("#autosave")).toHaveAttribute("data-version", "2");
  await writeDisk(page, "model.archimate", BASIC);
  await page.reload();
  await expect(page.locator("#status")).toHaveText("Restored model.archimate");
  await page.click("#save");
  await press(page, "changed", "Cancel");
  expect(await diskText(page)).toBe(BASIC);

  await page.click("#new-model");
  await isSaved(page, "new model.archimate");
  expect(await keptFiles(page)).toBe(1);
  await page.click("#recent-menu");
  await page.locator(".menu button", { hasText: "Clear List…" }).click();
  await expect.poll(() => keptFiles(page)).toBe(0);
  await context.close();
});

test("where the browser does not show its pickers, Open and Save work as without them", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  await page.evaluate(() => {
    const refuse = async () => {
      throw new DOMException("not in a frame", "SecurityError");
    };
    Object.assign(window, { showOpenFilePicker: refuse, showSaveFilePicker: refuse });
  });
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), openButton(page).click()]);
  await chooser.setFiles({ name: "classic.archimate", mimeType: "application/xml", buffer: Buffer.from(BASIC) });
  await isSaved(page, "classic.archimate");
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  expect(download.suggestedFilename()).toBe("classic.archimate");
});

test("a browser without the API: Save is a download, and there is no Save As…", async ({ browser }) => {
  // Not `page`: that one has the fakes.
  const context = await browser.newContext();
  await context.addInitScript(() => {
    for (const name of ["showOpenFilePicker", "showSaveFilePicker"]) delete (window as unknown as Record<string, unknown>)[name];
  });
  const page = await context.newPage();
  await page.goto("/");
  await expect(page.locator("#status")).toHaveText("Ready.");
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), openButton(page).click()]);
  await chooser.setFiles({ name: "model.archimate", mimeType: "application/xml", buffer: Buffer.from(BASIC) });
  await rename(page, "Customer", "Client");
  await page.click("#export-menu");
  await expect(page.locator(".menu button", { hasText: "View as Image…" })).toBeVisible();
  await expect(page.locator(".menu button", { hasText: "Save As…" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  expect(download.suggestedFilename()).toBe("model.archimate");
  await isSaved(page);
  await context.close();
});
