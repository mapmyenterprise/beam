// Export a view as PNG, JPEG, SVG or PDF, after Archi's "Export View As Image"
// (sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/diagram/util/DiagramUtils.java
// createModelReferencedImage; com.archimatetool.export.svg): the area of all figures and
// connections plus a 10 px margin (for bitmaps 10 px of the output, whatever the scale), scale
// 25–400 % for bitmaps, white background, vector output for SVG and PDF.

import { t } from "./i18n";
import { renderSvg, type RenderView } from "./render";

export type ImageFormat = "png" | "jpeg" | "svg" | "pdf";

const MARGIN = 10;

/** Archi's `getMinimumBounds`: the union of all figures and connection points. */
export function contentBounds(view: RenderView): { x: number; y: number; width: number; height: number } | null {
  let x1 = Infinity,
    y1 = Infinity,
    x2 = -Infinity,
    y2 = -Infinity;
  for (const n of view.nodes) {
    x1 = Math.min(x1, n.x);
    y1 = Math.min(y1, n.y);
    x2 = Math.max(x2, n.x + n.width);
    y2 = Math.max(y2, n.y + n.height);
  }
  for (const c of view.connections) {
    for (const [x, y] of c.points) {
      x1 = Math.min(x1, x);
      y1 = Math.min(y1, y);
      x2 = Math.max(x2, x);
      y2 = Math.max(y2, y);
    }
  }
  return x1 === Infinity ? null : { x: x1, y: y1, width: x2 - x1, height: y2 - y1 };
}

/**
 * A standalone SVG of the view: no selection or editing handles, images embedded as data URLs,
 * fonts set inline, `viewBox` = content bounds plus `margin` (model units).
 */
export function exportSvg(
  view: RenderView,
  imageData: (path: string) => string | undefined,
  margin = MARGIN,
  background = true,
): { svg: SVGSVGElement; width: number; height: number } {
  const svg = renderSvg(view, { imageUrl: imageData, selected: new Set(), invalid: new Set() });
  svg.querySelectorAll(".conn-hit, .conn-label, .selection, .handle, .bend, .bend-new, .conn-end, .nest-target, .connect-outline").forEach((e) => e.remove());
  const b = contentBounds(view) ?? { x: 0, y: 0, width: 100 - 2 * margin, height: 100 - 2 * margin };
  const box = { x: b.x - margin, y: b.y - margin, width: b.width + 2 * margin, height: b.height + 2 * margin };
  svg.setAttribute("xmlns", "http://www.w3.org/2000/svg");
  svg.setAttribute("viewBox", `${box.x} ${box.y} ${box.width} ${box.height}`);
  svg.setAttribute("width", String(box.width));
  svg.setAttribute("height", String(box.height));
  const style = document.createElementNS("http://www.w3.org/2000/svg", "style");
  style.textContent = `text { font-family: "Segoe UI", system-ui, sans-serif; font-size: 12px; }`;
  svg.insertBefore(style, svg.firstChild);
  if (background) {
    const bg = document.createElementNS("http://www.w3.org/2000/svg", "rect");
    for (const [k, v] of Object.entries({ x: box.x, y: box.y, width: box.width, height: box.height, fill: "#ffffff" })) bg.setAttribute(k, String(v));
    svg.insertBefore(bg, style.nextSibling);
  }
  return { svg, width: box.width, height: box.height };
}

const serialize = (svg: SVGSVGElement) => `<?xml version="1.0" encoding="UTF-8"?>\n${new XMLSerializer().serializeToString(svg)}`;

/** Render to PNG or JPEG at `scale` (0.25–4): 10 px margin in the output, white background. */
async function raster(
  view: RenderView,
  imageData: (path: string) => string | undefined,
  scale: number,
  type: "image/png" | "image/jpeg",
  margin = MARGIN,
  border?: string,
): Promise<Blob> {
  const s = border ? scale : Math.min(Math.max(scale, 0.25), 4);
  const { svg, width, height } = exportSvg(view, imageData, margin / s);
  const w = Math.round(width * s);
  const h = Math.round(height * s);
  svg.setAttribute("width", String(w));
  svg.setAttribute("height", String(h));
  const url = URL.createObjectURL(new Blob([serialize(svg)], { type: "image/svg+xml" }));
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d")!;
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, w, h);
    ctx.drawImage(img, 0, 0, w, h);
    if (border) {
      ctx.strokeStyle = border;
      ctx.lineWidth = 1;
      ctx.strokeRect(0.5, 0.5, w - 1, h - 1);
    }
    return await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob((b) => (b ? resolve(b) : reject(new Error(t("Could not encode the image")))), type, 0.92),
    );
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Pixels of an SVG image in a PDF, per unit of the view. */
const PDF_IMAGE_SCALE = 4;

/**
 * An SVG image as PNG: svg2pdf would read a file from anywhere into the page and draw what it knows
 * of it, the browser draws it as a picture.
 */
async function rasterise(image: SVGImageElement) {
  if (!image.getAttribute("href")?.startsWith("data:image/svg+xml")) return;
  const canvas = document.createElement("canvas");
  canvas.width = Math.ceil(Number(image.getAttribute("width")) * PDF_IMAGE_SCALE);
  canvas.height = Math.ceil(Number(image.getAttribute("height")) * PDF_IMAGE_SCALE);
  const picture = new Image();
  picture.src = image.getAttribute("href")!;
  try {
    await picture.decode();
    canvas.getContext("2d")!.drawImage(picture, 0, 0, canvas.width, canvas.height);
    image.setAttribute("href", canvas.toDataURL("image/png"));
  } catch {
    // Damaged: left out, as in the view.
    image.remove();
  }
}

/** Vector PDF, one page the size of the view (jsPDF + svg2pdf.js, loaded on demand). */
async function pdf(view: RenderView, imageData: (path: string) => string | undefined): Promise<Blob> {
  const [{ jsPDF }] = await Promise.all([import("jspdf"), import("svg2pdf.js")]);
  const { svg, width, height } = exportSvg(view, imageData);
  await Promise.all([...svg.querySelectorAll("image")].map(rasterise));
  // svg2pdf needs the element laid out in the document.
  svg.style.position = "absolute";
  svg.style.left = "-100000px";
  document.body.appendChild(svg);
  try {
    const doc = new jsPDF({ unit: "pt", format: [width, height], orientation: width > height ? "landscape" : "portrait" });
    await doc.svg(svg, { x: 0, y: 0, width, height });
    return doc.output("blob");
  } finally {
    svg.remove();
  }
}

/** The exported file for a view. */
export async function exportView(view: RenderView, format: ImageFormat, scale: number, imageData: (path: string) => string | undefined): Promise<Blob> {
  switch (format) {
    case "svg":
      return new Blob([serialize(exportSvg(view, imageData).svg)], { type: "image/svg+xml" });
    case "pdf":
      return pdf(view, imageData);
    case "jpeg":
      return raster(view, imageData, scale, "image/jpeg");
    default:
      return raster(view, imageData, scale, "image/png");
  }
}

/** Archi's `DiagramUtils.createImage(model, 1, 10)` for the clipboard: actual size and a 10 px margin, `dpr` pixels per px. */
export async function viewPng(view: RenderView, imageData: (path: string) => string | undefined, dpr: number): Promise<Blob> {
  const scale = Math.min(Math.max(dpr, 0.25), 4);
  return raster(view, imageData, scale, "image/png", MARGIN * scale);
}

/**
 * Archi's template thumbnail (`TemplateUtils.createThumbnailImage`): the view at most 512 x 512
 * (never enlarged; the size check counts 10 px padding on each side), 5 px margin, a 1 px border in
 * RGB 64,64,64.
 */
export async function thumbnailPng(view: RenderView, imageData: (path: string) => string | undefined): Promise<Blob> {
  const b = contentBounds(view) ?? { x: 0, y: 0, width: 100, height: 100 };
  const ratio = Math.min(1, 512 / (b.width + 20), 512 / (b.height + 20));
  return raster(view, imageData, ratio, "image/png", 5, "rgb(64,64,64)");
}
