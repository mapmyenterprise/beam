// The import review (story 61.2) as the tests drive it: pick files, look at the plan, apply it.
import { expect, type Page } from "@playwright/test";

export type Upload = { name: string; mimeType: string; buffer: Buffer };
export type Entry = "CSV into this Model…" | "Model into this Model (merge)…" | "Open Exchange File into this Model…";

export const CSV_HEAD = '"ID","Type","Name","Documentation","Specialization"\n';
export const text = (name: string, content: string): Upload => ({ name, mimeType: "text/plain", buffer: Buffer.from(content) });

export const review = (page: Page) => page.locator("dialog.import-review");
export const action = (page: Page, name: string) => review(page).locator(`[data-action="${name}"]`);

/** Import ▾ `entry`, with these files. */
export async function pickImport(page: Page, entry: string, files: string | string[] | Upload | Upload[]) {
  await page.click("#import-menu");
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.locator(".menu").getByRole("menuitem", { name: entry, exact: true }).click()]);
  await chooser.setFiles(files);
}

/** The plan is there and the page is not busy with it. */
export async function planned(page: Page) {
  await expect(review(page)).toBeVisible();
  await expect(review(page)).not.toHaveAttribute("aria-busy", "true");
  await expect(review(page).locator(".imp-nothing:visible, .cmp-row:visible").first()).toBeVisible();
}

/** Press Apply; the message at the end, with what Archi would say. */
export async function apply(page: Page) {
  await action(page, "apply").click();
  const done = page.locator("dialog.status-dialog");
  await expect(done).toBeVisible();
  await expect(review(page)).toHaveCount(0);
  return done;
}

export const ok = (page: Page) => page.locator("dialog.status-dialog, dialog.error-dialog").getByRole("button", { name: "OK" }).click();

/** Import files with nothing to decide. */
export async function importNow(page: Page, entry: Entry, files: Parameters<typeof pickImport>[2]) {
  await pickImport(page, entry, files);
  await planned(page);
  await apply(page);
  await ok(page);
}
