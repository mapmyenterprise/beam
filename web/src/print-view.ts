// Print a view (story 90g), after Archi's `PrintDiagramAction`: `PrintModeDialog` (Tiled, Fit Page,
// Fit Width, Fit Height), then Draw2d's `PrintFigureOperation`: pages row by row from the top left,
// tiled at the size on screen, else scaled to the page in both directions, its width or its height.
// A browser only breaks pages downwards, so Beam cuts the pages itself; that needs the paper size,
// which Archi asks in the system's printer dialog.

import { dialog } from "./exchange";
import { contentBounds, exportSvg } from "./export-image";
import { t } from "./i18n";
import type { RenderView } from "./render";

export type PrintMode = "tile" | "page" | "width" | "height";

/** Paper sizes in mm, portrait. */
const PAPER: Record<string, [number, number]> = { A4: [210, 297], A3: [297, 420], Letter: [215.9, 279.4], Tabloid: [279.4, 431.8] };
/** Page margin in mm: what printers can usually print. */
const PAGE_MARGIN = 10;
/** Space around the content in view units, so that lines at its edge are printed whole. */
const CONTENT_MARGIN = 5;
/** CSS pixels per mm. */
const PX = 96 / 25.4;

type Size = { width: number; height: number };

/** How a content of `size` is cut into pages that show `area` (both in px): the scale and the pages' origins. */
export function layoutPages(size: Size, area: Size, mode: PrintMode) {
  const xScale = area.width / size.width;
  const yScale = area.height / size.height;
  const scale = mode === "page" ? Math.min(xScale, yScale) : mode === "width" ? xScale : mode === "height" ? yScale : 1;
  const step = { x: area.width / scale, y: area.height / scale };
  // A page must show more than a rounding error of the content.
  const starts = (length: number, by: number) => Array.from({ length: Math.max(1, Math.ceil(length / by - 1e-6)) }, (_, i) => i * by);
  const pages = starts(size.height, step.y).flatMap((y) => starts(size.width, step.x).map((x) => ({ x, y })));
  return { scale, step, pages };
}

function choice(name: string, options: [string, string][], value: string, text: string): [HTMLLabelElement, HTMLSelectElement] {
  const select = document.createElement("select");
  select.id = name;
  for (const [v, label] of options) select.add(new Option(label, v, false, v === value));
  const row = document.createElement("label");
  row.className = "opt row";
  row.append(Object.assign(document.createElement("span"), { textContent: text }), select);
  return [row, select];
}

let lastPaper = "A4";

/** Ask for the print mode and the paper, then open the browser's print dialog. */
export async function printView(view: RenderView, imageData: (path: string) => string | undefined) {
  const b = contentBounds(view);
  const modes: [PrintMode, string][] = [
    ["tile", t("Tiled")],
    ["page", t("Fit Page")],
    ["width", t("Fit Width")],
    ["height", t("Fit Height")],
  ];
  const papers = Object.keys(PAPER).map((p): [string, string] => [p, p]);
  const turns: [string, string][] = [
    ["portrait", t("Portrait")],
    ["landscape", t("Landscape")],
  ];
  const [modeRow, mode] = choice("print-mode", modes, "tile", t("Size"));
  const [paperRow, paper] = choice("print-paper", papers, lastPaper, t("Paper"));
  const [turnRow, turn] = choice("print-orientation", turns, b && b.width > b.height ? "landscape" : "portrait", t("Orientation"));
  const count = Object.assign(document.createElement("p"), { className: "muted small", id: "print-pages" });
  const plan = () => pageSetup(view, mode.value as PrintMode, paper.value, turn.value === "landscape");
  const show = () => {
    const n = plan().pages.length;
    count.textContent = n === 1 ? t("1 page") : t("{n} pages", { n });
  };
  for (const s of [mode, paper, turn]) s.addEventListener("change", show);
  show();
  const ok = await dialog(
    t("Print"),
    [modeRow, paperRow, turnRow, count],
    [
      { label: t("Cancel"), value: "" },
      { label: t("Print…"), value: "ok", primary: true },
    ],
    "print-dialog",
  );
  if (ok !== "ok") return;
  lastPaper = paper.value;
  await printPages(view, plan(), imageData);
}

function pageSetup(view: RenderView, mode: PrintMode, paper: string, landscape: boolean) {
  const [short, long] = PAPER[paper];
  const [w, h] = landscape ? [long, short] : [short, long];
  const area = { width: (w - 2 * PAGE_MARGIN) * PX, height: (h - 2 * PAGE_MARGIN) * PX };
  const b = contentBounds(view) ?? { width: 0, height: 0 };
  const size = { width: b.width + 2 * CONTENT_MARGIN, height: b.height + 2 * CONTENT_MARGIN };
  return { ...layoutPages(size, area, mode), w, h };
}

async function printPages(view: RenderView, plan: ReturnType<typeof pageSetup>, imageData: (path: string) => string | undefined) {
  const { svg } = exportSvg(view, imageData, CONTENT_MARGIN);
  const [left, top] = svg.getAttribute("viewBox")!.split(" ").map(Number);
  svg.setAttribute("width", String(plan.step.x * plan.scale));
  svg.setAttribute("height", String(plan.step.y * plan.scale));
  const root = document.createElement("div");
  root.id = "print-root";
  const urls: string[] = [];
  const images: HTMLImageElement[] = [];
  for (const p of plan.pages) {
    // Each page is a picture of its own: gradients and clips are found by id inside it.
    svg.setAttribute("viewBox", `${left + p.x} ${top + p.y} ${plan.step.x} ${plan.step.y}`);
    const url = URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(svg)], { type: "image/svg+xml" }));
    urls.push(url);
    const img = new Image();
    img.src = url;
    images.push(img);
    const page = document.createElement("div");
    page.className = "print-page";
    page.append(img);
    root.append(page);
  }
  const style = document.createElement("style");
  style.textContent =
    `@page { size: ${plan.w}mm ${plan.h}mm; margin: 0; }` +
    `@media print { #print-root .print-page { width: ${plan.w}mm; height: ${plan.h}mm; padding: ${PAGE_MARGIN}mm; } }`;
  root.append(style);
  const title = document.title;
  const cleanUp = () => {
    root.remove();
    document.body.classList.remove("printing");
    document.title = title;
    urls.forEach((u) => URL.revokeObjectURL(u));
  };
  try {
    await Promise.all(images.map((i) => i.decode()));
    document.body.append(root);
    document.body.classList.add("printing");
    // The name of the print job (and of a PDF file), as Archi's.
    document.title = view.name || title;
    window.addEventListener("afterprint", cleanUp, { once: true });
    window.print();
  } catch (e) {
    window.removeEventListener("afterprint", cleanUp);
    cleanUp();
    throw e;
  }
}
