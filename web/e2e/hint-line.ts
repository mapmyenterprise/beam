import { expect, type Page } from "./test";

/** The hint line says `text`, and all of it can be read: nothing cuts it off or covers it (bug 193). */
export async function expectWholeHint(page: Page, text: string | RegExp) {
  await expect(page.locator("#hint")).toHaveText(text);
  const hidden = await page.locator("#hint").evaluate((el) => {
    // Clicks go through it to the view: only for the question what is on top it takes them.
    el.style.pointerEvents = "auto";
    const range = document.createRange();
    range.selectNodeContents(el);
    const lines = [...range.getClientRects()];
    const box = el.getBoundingClientRect();
    const problems = lines.length ? [] : ["no text"];
    for (const r of lines) {
      if (
        r.left < Math.max(0, box.left) ||
        r.right > Math.min(innerWidth, box.right) ||
        r.top < Math.max(0, box.top) ||
        r.bottom > Math.min(innerHeight, box.bottom)
      )
        problems.push(`cut off at ${r.left},${r.top}`);
      for (const x of [r.left + 1, (r.left + r.right) / 2, r.right - 1])
        if (document.elementFromPoint(x, (r.top + r.bottom) / 2) !== el) problems.push(`covered at ${x},${r.top}`);
    }
    el.style.pointerEvents = "";
    return problems;
  });
  expect(hidden).toEqual([]);
}
